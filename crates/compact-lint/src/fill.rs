//! The `fill-constraints` subcommand: measure every tagged circuit and write the value in.
//!
//! Scope is the constraints annotations that already exist. A circuit with no annotation
//! is `fix`'s job, so this pass never adds one.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::config::{self, Config, ConfigError, ConstraintsConfig};
use crate::diagnostic::{Badge, Diagnostic, FixPreview, Level, Span};
use crate::edit::{DocOp, Edit, EditKind, WriteError, apply, newline_of, write_atomically};
use crate::measure::{self, Compiler, Constraints, MeasureError};
use crate::report::{Position, RuleId};
use crate::rules::{ConstraintSite, LintError, Linter};
use crate::source::{Resolver, Source};
use crate::target::{self, TargetError};
use crate::timing::{Phase, Timings};

#[derive(Debug, Error)]
pub enum FillError {
    #[error(transparent)]
    Target(#[from] TargetError),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Lint(#[from] LintError),
    #[error(transparent)]
    Measure(#[from] MeasureError),
    #[error(transparent)]
    Write(#[from] WriteError),
    #[error("cannot read {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("refusing to write {path}: it changed during the run")]
    Changed { path: PathBuf },
    #[error("cannot create a temporary directory for the dry-run compile")]
    Scratch(#[source] std::io::Error),
    #[error(
        "{} compile into one artifact directory, {}; rename one of them",
        list(sources),
        directory.display()
    )]
    SharedArtifact {
        directory: PathBuf,
        sources: Vec<PathBuf>,
    },
}

/// Paths as one comma-separated line, for an error message.
fn list(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Everything the subcommand needs, already resolved from flags and env.
pub struct Options {
    pub paths: Vec<PathBuf>,
    pub config_path: Option<PathBuf>,
    pub dry_run: bool,
    /// Read each contract's `circuit-info.json` instead of compiling.
    pub no_compile: bool,
    pub compact_bin: OsString,
    /// `--artifacts`; none takes `constraints.artifacts` under the config's directory.
    pub artifacts: Option<PathBuf>,
}

/// The artifacts tree, and how a file written into it spells the source it measured.
struct Artifacts {
    directory: PathBuf,
    /// The config's directory, which a recorded source path is relative to.
    base: PathBuf,
    /// The directory the TypeScript builder records a source relative to.
    source_root: PathBuf,
}

impl Artifacts {
    fn new(constraints: &ConstraintsConfig, flag: Option<&Path>, base: &Path, cwd: &Path) -> Self {
        let directory = flag.map_or_else(|| base.join(&constraints.artifacts), Path::to_owned);
        // `--artifacts` moves only the tree that is read and written: the builder's sources
        // stay where the config puts them.
        let source_root = constraints.source_root.clone().unwrap_or_else(|| {
            constraints
                .artifacts
                .parent()
                .unwrap_or(Path::new(""))
                .join(config::DEFAULT_SOURCE_DIR)
        });
        let base = target::normalize(&cwd.join(base));
        Self {
            directory,
            source_root: target::normalize(&base.join(source_root)),
            base,
        }
    }

    /// The compiled file as an absolute path with no `.` or `..` part.
    fn absolute(source: &Path, cwd: &Path) -> PathBuf {
        target::normalize(&cwd.join(source))
    }

    /// The compiled file as its artifact records it: relative to the config's directory,
    /// with forward slashes.
    fn recorded(&self, source: &Path, cwd: &Path) -> String {
        let absolute = Self::absolute(source, cwd);
        spelled(absolute.strip_prefix(&self.base).unwrap_or(&absolute))
    }

    /// The directories a recorded source may be relative to: the config's directory, then
    /// the source root.
    fn roots(&self) -> Vec<PathBuf> {
        let mut roots = vec![self.base.clone()];
        if self.source_root != self.base {
            roots.push(self.source_root.clone());
        }
        roots
    }
}

/// A relative path with forward slashes.
fn spelled(path: &Path) -> String {
    path.components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// The diagnostics and the counts behind the summary.
pub struct Outcome {
    pub diagnostics: Vec<Diagnostic>,
    pub filled: usize,
    /// Files that took a value.
    pub files: usize,
    /// Files the run read, changed or not.
    pub checked: usize,
}

/// One file's annotations and the contract they are measured through.
struct Work {
    path: PathBuf,
    text: String,
    sites: Vec<ConstraintSite>,
    source: Source,
}

/// Runs the subcommand with `cwd` as the working directory.
/// # Errors
/// Returns an error when the config, the file walk, the parser, the compiler or a write
/// fails.
pub fn run(options: &Options, cwd: &Path, timings: &mut Timings) -> Result<Outcome, FillError> {
    let walk = Phase::start("config and walk");
    let target = target::resolve(&options.paths, options.config_path.as_deref(), cwd)?;
    let resolver = Resolver::new(
        &target.config,
        &target.base,
        cwd,
        target.config_path.as_deref(),
    )?;
    walk.stop(timings, format!("{} files matched", target.files.len()));
    let tag = target.config.constraints.tag.clone();

    let sources = Phase::start("resolve sources");
    let mut linter = Linter::new()?;
    let mut work = Vec::new();
    for path in &target.files {
        let text = std::fs::read_to_string(path).map_err(|source| FillError::Read {
            path: path.clone(),
            source,
        })?;
        let sites = linter.constraint_sites(path, &text, &target.config)?;
        if sites.is_empty() {
            continue;
        }
        let source = resolver.resolve(path);
        work.push(Work {
            path: path.clone(),
            text,
            sites,
            source,
        });
    }

    sources.stop(timings, format!("{} files with annotations", work.len()));

    let artifacts = Artifacts::new(
        &target.config.constraints,
        options.artifacts.as_deref(),
        &target.base,
        cwd,
    );
    let measured = measure_sources(
        &work,
        options,
        target.config.constraints.compiler.as_ref(),
        cwd,
        &artifacts,
        timings,
    )?;

    let rewrite = Phase::start("parse and rewrite");
    let mut outcome = Outcome {
        diagnostics: Vec::new(),
        filled: 0,
        files: 0,
        checked: target.files.len(),
    };
    let writes: Vec<(&Work, String)> = work
        .iter()
        .filter_map(|file| {
            fill_file(file, &measured, &tag, &target.config, options, &mut outcome)
                .map(|fixed| (file, fixed))
        })
        .collect();

    if !options.dry_run {
        // A compile can run for minutes; every file is checked before the first write.
        for (file, _) in &writes {
            ensure_unchanged(file)?;
        }
        for (file, fixed) in &writes {
            write_atomically(&file.path, fixed)?;
        }
    }
    rewrite.stop(
        timings,
        format!("{} values in {} files", outcome.filled, outcome.files),
    );
    Ok(outcome)
}

fn ensure_unchanged(file: &Work) -> Result<(), FillError> {
    let current = std::fs::read_to_string(&file.path).map_err(|source| FillError::Read {
        path: file.path.clone(),
        source,
    })?;
    if current == file.text {
        Ok(())
    } else {
        Err(FillError::Changed {
            path: file.path.clone(),
        })
    }
}

/// Compiles each distinct source once, or reads its artifact under `--no-compile`.
fn measure_sources(
    work: &[Work],
    options: &Options,
    version: Option<&String>,
    cwd: &Path,
    artifacts: &Artifacts,
    timings: &mut Timings,
) -> Result<BTreeMap<PathBuf, BTreeMap<String, Constraints>>, FillError> {
    let mut sources: Vec<&PathBuf> = work
        .iter()
        .filter_map(|file| match &file.source {
            Source::Found(source) => Some(source),
            Source::Missing(_) => None,
        })
        .collect();
    sources.sort();
    sources.dedup();
    ensure_own_directories(&sources, artifacts, cwd)?;

    let mut compiler = Compiler {
        binary: options.compact_bin.clone(),
        version: version.cloned(),
        artifacts: artifacts.directory.clone(),
        cwd: cwd.to_owned(),
    };

    let mut measured = BTreeMap::new();
    for source in sources {
        let phase = Phase::start(if options.no_compile {
            "read artifact"
        } else {
            "compile"
        });
        let (list, detail) = if options.no_compile {
            let path = measure::locate(&artifacts.directory, source)?;
            let list = measure::read_artifact_for(
                &path,
                source,
                &Artifacts::absolute(source, cwd),
                &artifacts.roots(),
            )?;
            (list, path.display().to_string())
        } else if options.dry_run {
            // A preview writes nothing to the project, so it compiles into a directory that
            // is removed once the compile ends.
            let scratch = tempfile::tempdir().map_err(FillError::Scratch)?;
            scratch.path().clone_into(&mut compiler.artifacts);
            let list = compiler.measure(source)?;
            (list, source.display().to_string())
        } else {
            let list = compiler.measure(source)?;
            measure::write_artifact(
                &artifacts.directory,
                source,
                &artifacts.recorded(source, cwd),
                &list,
            )?;
            (list, source.display().to_string())
        };
        phase.stop(timings, detail);

        measured.insert(
            source.clone(),
            list.iter()
                .map(|entry| (entry.name.clone(), Constraints::from(entry)))
                .collect(),
        );
    }
    Ok(measured)
}

/// Refuses sources that would compile into one artifact directory, which takes only a file's
/// name, before anything is compiled or read: the last compile would win and a later
/// `--no-compile` would apply its measurements to every one of them. Names that differ only
/// in case are one directory on the default macOS and Windows file systems.
fn ensure_own_directories(
    sources: &[&PathBuf],
    artifacts: &Artifacts,
    cwd: &Path,
) -> Result<(), FillError> {
    let mut by_directory: BTreeMap<String, (PathBuf, BTreeMap<PathBuf, PathBuf>)> = BTreeMap::new();
    for source in sources {
        let path = measure::artifact_path(&artifacts.directory, source);
        let key = path.to_string_lossy().to_lowercase();
        by_directory
            .entry(key)
            .or_insert_with(|| (path, BTreeMap::new()))
            .1
            .insert(Artifacts::absolute(source, cwd), (*source).clone());
    }

    match by_directory
        .into_values()
        .find(|(_, spelled)| spelled.len() > 1)
    {
        Some((path, spelled)) => Err(FillError::SharedArtifact {
            directory: path.parent().map_or_else(|| path.clone(), Path::to_owned),
            sources: spelled.into_values().collect(),
        }),
        None => Ok(()),
    }
}

/// Records what changed and what could not be measured, and returns the rewritten text
/// when an annotation changed.
fn fill_file(
    file: &Work,
    measured: &BTreeMap<PathBuf, BTreeMap<String, Constraints>>,
    tag: &crate::doc::Tag,
    config: &Config,
    options: &Options,
    outcome: &mut Outcome,
) -> Option<String> {
    let badge = if options.dry_run {
        Badge::Fixable
    } else {
        Badge::Fixed
    };
    let newline = newline_of(&file.text);

    let source = match &file.source {
        Source::Found(source) => source,
        Source::Missing(tried) => {
            let level = config.rules.get(RuleId::CONSTRAINTS_UNMEASURABLE);
            if level != Level::Off {
                outcome
                    .diagnostics
                    .push(unmeasurable(&file.path, tried, level));
            }
            return None;
        }
    };
    let constraints = measured.get(source);
    let unmeasured_level = config.rules.get(RuleId::CONSTRAINTS_UNMEASURED);

    let mut edits = Vec::new();
    for site in &file.sites {
        let Some(measurement) = constraints.and_then(|found| found.get(&site.circuit)) else {
            if unmeasured_level != Level::Off {
                outcome.diagnostics.push(unmeasured(
                    &file.path,
                    site,
                    source,
                    tag,
                    unmeasured_level,
                ));
            }
            continue;
        };

        let value = measurement.value();
        if value == site.measurement() {
            continue;
        }

        let edit = Edit {
            span: Span::columns(site.position, tag.as_str().len()),
            rule: RuleId::FILL,
            message: format!("set {tag} to {value}"),
            kind: EditKind::Doc {
                range: site.doc.range.clone(),
                indent: site.doc.indent,
                op: DocOp::SetTagValue {
                    line: site.line_offset,
                    tag: tag.to_string(),
                    value,
                },
            },
        };

        let after = apply(&file.text, std::slice::from_ref(&edit), newline);
        let title = crate::fix::title(&edit, badge);
        outcome.diagnostics.push(
            Diagnostic::new(
                file.path.clone(),
                RuleId::FILL,
                Level::Info,
                format!(
                    "Circuit `{}` measures {}.",
                    site.circuit,
                    measurement.value()
                ),
            )
            .at(edit.span)
            .fixed_by(FixPreview::between(title, &file.text, &after), badge),
        );
        edits.push(edit);
    }

    if edits.is_empty() {
        return None;
    }

    outcome.filled += edits.len();
    outcome.files += 1;
    Some(apply(&file.text, &edits, newline))
}

/// A tagged circuit whose source compiled but produced no measurement for its name.
fn unmeasured(
    path: &Path,
    site: &ConstraintSite,
    source: &Path,
    tag: &crate::doc::Tag,
    level: Level,
) -> Diagnostic {
    Diagnostic::new(
        path,
        RuleId::CONSTRAINTS_UNMEASURED,
        level,
        format!("Circuit `{}` has no measurement.", site.circuit),
    )
    .at(Span::columns(site.position, tag.as_str().len()))
    .advise(format!(
        "It is measured through {}, which exports no circuit of that name.",
        source.display()
    ))
}

/// A file no template, glob or override resolves a measurement source for.
fn unmeasurable(path: &Path, tried: &[PathBuf], level: Level) -> Diagnostic {
    let tried: Vec<String> = tried
        .iter()
        .map(|path| path.display().to_string())
        .collect();

    Diagnostic::new(
        path,
        RuleId::CONSTRAINTS_UNMEASURABLE,
        level,
        format!("No measurement source for {}.", path.display()),
    )
    .at(Span::columns(Position::file_start(), 1))
    .advise(format!(
        "Tried {}; add one, or name it in constraints.overrides.",
        if tried.is_empty() {
            "nothing".to_owned()
        } else {
            tried.join(", ")
        }
    ))
}

#[cfg(test)]
mod tests {
    use super::{Artifacts, Position, unmeasurable, unmeasured};
    use crate::config::ConstraintsConfig;
    use crate::diagnostic::Level;
    use crate::doc::Tag;
    use crate::rules::{ConstraintSite, DocRef};
    use std::path::{Path, PathBuf};

    #[test]
    fn the_source_root_defaults_to_src_beside_the_configured_artifacts_tree() {
        let repo = Path::new("/repo");
        let constraints = ConstraintsConfig {
            artifacts: PathBuf::from("contracts/artifacts"),
            ..ConstraintsConfig::default()
        };

        let from_config = Artifacts::new(&constraints, None, repo, repo);
        let from_flag = Artifacts::new(
            &constraints,
            Some(Path::new("../build/artifacts")),
            repo,
            Path::new("/repo/contracts"),
        );
        let default = Artifacts::new(
            &ConstraintsConfig::default(),
            Some(Path::new("build/artifacts")),
            repo,
            repo,
        );

        assert_eq!(from_config.source_root, Path::new("/repo/contracts/src"));
        assert_eq!(
            from_flag.source_root,
            Path::new("/repo/contracts/src"),
            "`--artifacts` does not move the source root"
        );
        assert_eq!(default.source_root, Path::new("/repo/src"));
    }

    #[test]
    fn a_configured_source_root_is_relative_to_the_config_directory() {
        let repo = Path::new("/repo");
        let constraints = ConstraintsConfig {
            source_root: Some(PathBuf::from("./lib/../contracts/lib")),
            ..ConstraintsConfig::default()
        };

        let artifacts = Artifacts::new(&constraints, None, repo, repo);

        assert_eq!(artifacts.source_root, Path::new("/repo/contracts/lib"));
        assert_eq!(artifacts.roots(), [repo, Path::new("/repo/contracts/lib")]);
    }

    #[test]
    fn a_source_is_recorded_from_the_config_directory_with_no_dot_parts() {
        let repo = Path::new("/repo");
        let artifacts = Artifacts::new(&ConstraintsConfig::default(), None, repo, repo);

        assert_eq!(
            artifacts.recorded(
                Path::new("../access/test/mocks/MockOwnable.compact"),
                Path::new("/repo/src/token")
            ),
            "src/access/test/mocks/MockOwnable.compact"
        );
    }

    #[test]
    fn an_unmeasured_circuit_names_the_source_in_its_advice() {
        let site = ConstraintSite {
            circuit: "initialize".to_owned(),
            position: Position {
                line: 30,
                column: 6,
            },
            line_offset: 2,
            value: "k=?, rows=?".to_owned(),
            doc: DocRef {
                range: 0..1,
                indent: 2,
            },
        };

        let diagnostic = unmeasured(
            Path::new("src/access/Ownable.compact"),
            &site,
            Path::new("src/access/test/mocks/MockOwnable.compact"),
            &Tag::new("@constraints"),
            Level::Warn,
        );

        assert_eq!(
            diagnostic.message,
            "Circuit `initialize` has no measurement."
        );
        assert!(
            diagnostic.advice[0].contains("MockOwnable.compact"),
            "{:?}",
            diagnostic.advice
        );
    }

    #[test]
    fn an_unmeasurable_file_lists_every_candidate_it_tried() {
        let diagnostic = unmeasurable(
            Path::new("src/orphan/Orphan.compact"),
            &[PathBuf::from("a.compact"), PathBuf::from("b.compact")],
            Level::Warn,
        );

        assert_eq!(
            diagnostic.advice[0],
            "Tried a.compact, b.compact; add one, or name it in constraints.overrides."
        );
    }
}
