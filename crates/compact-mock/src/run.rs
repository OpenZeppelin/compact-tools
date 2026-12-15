//! The `generate` and `build` runs of the `compact-mock` binary, callable in process.
//!
//! compact-mock's own lines go to the caller's [`Streams`]. The compiler child's stderr
//! inherits fd 2, so a caller that needs the two in order passes the real, unbuffered
//! stderr. A failed write to `err` stops the run at once with [`Halt::Stderr`].

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::build;
use crate::config::{self, Config, Paths};
use crate::error::{BuildError, ConfigError, Error, OutputError};
use crate::output::{self, Target, Written};
use crate::own::{self, Produced};
use crate::plan::{self, Analysis, MockPlan, Scope, Status};
use crate::scope::Files;

/// Exit code for a `compact compile` failure.
pub const EXIT_COMPILE: u8 = 1;

/// Exit code for a usage, config, IO, parse, planning or ownership error.
pub const EXIT_ERROR: u8 = 2;

/// What `generate` selects.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    /// Generated mock names to restrict the run to; all mocks when empty.
    pub names: Vec<String>,
    /// TOML file holding `[mock]`, instead of the nearest `compact.toml` upward.
    pub config: Option<PathBuf>,
    /// Only mocks of modules under this directory; stale removal stays inside it.
    pub dir: Option<PathBuf>,
    /// compact-compiler file globs a mock's module source or generated source must match.
    /// Deletes nothing.
    pub only: Vec<String>,
}

/// A resolved `build`.
#[derive(Clone, Debug)]
pub struct Build {
    pub selection: Selection,
    /// Without the `+`.
    pub version: Option<String>,
    /// Already OR-ed with `SKIP_ZK` by the caller.
    pub skip_zk: bool,
    pub compact_bin: OsString,
    /// Passed to every `compact compile` before the paths.
    pub compile_args: Vec<String>,
}

/// compact-mock's own lines. The compiler child's stderr bypasses these and inherits fd 2.
pub struct Streams<'a> {
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
}

/// Why a run stopped before its end.
#[derive(Debug)]
pub enum Halt {
    /// Reported on `err`; [`EXIT_COMPILE`] or [`EXIT_ERROR`].
    Exit(u8),
    /// A write to `err` failed. Nothing was written or spawned after it.
    Stderr(io::Error),
}

/// `generate`, then one compile per plan.
/// # Errors
/// [`Halt`].
pub fn build(request: &Build, paths: &Paths, streams: &mut Streams<'_>) -> Result<(), Halt> {
    let plans = generate(&request.selection, paths, streams)?;
    // `build::Options` owns its fields, and the request stays the caller's.
    let options = build::Options {
        version: request.version.clone(),
        skip_zk: request.skip_zk,
        compact_bin: request.compact_bin.clone(),
        extra: request.compile_args.clone(),
    };
    for plan in &plans {
        if let Err(error) = build::compile(plan, &options, paths, streams.err) {
            let failed = matches!(error, BuildError::Failed { .. });
            report(&[&Error::from(error)], streams.err)?;
            return Err(Halt::Exit(if failed { EXIT_COMPILE } else { EXIT_ERROR }));
        }
        if writeln!(
            streams.out,
            "compiled {}",
            paths.show(&plan.artifacts.join(&plan.name))
        )
        .is_err()
        {
            return Err(fail(
                &[OutputError::Stdout {
                    source: io::Error::other("stdout closed"),
                }
                .into()],
                streams.err,
            ));
        }
    }
    let _ = streams.out.flush();
    line(
        streams.err,
        format_args!("compact-mock: {} compiled.", count(plans.len())),
    )
}

/// Plans, owns, writes and prints. Returns the plans written, in expansion order.
/// # Errors
/// [`Halt::Exit`] with [`EXIT_ERROR`] once the errors are reported, or [`Halt::Stderr`].
#[allow(
    clippy::too_many_lines,
    reason = "plan, own, write and print run in order"
)]
pub fn generate(
    selection: &Selection,
    paths: &Paths,
    streams: &mut Streams<'_>,
) -> Result<Vec<MockPlan>, Halt> {
    let config = load(selection, paths).map_err(|errors| fail(&errors, streams.err))?;
    let dir = match &selection.dir {
        Some(dir) => {
            let absolute = paths.absolute(dir);
            if !absolute.is_dir() {
                return Err(fail(
                    &[ConfigError::DirMissing {
                        dir: dir.display().to_string(),
                    }
                    .into()],
                    streams.err,
                ));
            }
            Some(absolute)
        }
        None => None,
    };
    if let Some(note) = dir
        .as_deref()
        .and_then(|dir| dir_note(dir, &config.src, paths))
    {
        line(streams.err, format_args!("compact-mock: {note}"))?;
        return Ok(Vec::new());
    }
    let mut names: Vec<String> = Vec::new();
    for name in &selection.names {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    let mut files = Files::new(paths.clone());
    let analysis = plan::analyze(
        &config,
        &mut files,
        Scope {
            dir: dir.as_deref(),
            names: &names,
            only: &selection.only,
        },
    );

    for note in &analysis.notes {
        line(streams.err, format_args!("compact-mock: {note}"))?;
    }
    for module in analysis.modules.iter().filter(|module| module.in_scope) {
        match &module.status {
            Status::Skipped(reason) => {
                line(
                    streams.err,
                    format_args!("compact-mock: skipped {}: {}", module.module, reason.text()),
                )?;
            }
            Status::Mocks { warnings, .. } => {
                for warning in warnings {
                    line(streams.err, format_args!("compact-mock: {warning}"))?;
                }
            }
            _ => {}
        }
    }
    let fatal = analysis.fatal();
    if !fatal.is_empty() {
        report(&fatal, streams.err)?;
        return Err(Halt::Exit(EXIT_ERROR));
    }

    let plans: Vec<MockPlan> = analysis.plans().into_iter().cloned().collect();
    if !selection.only.is_empty() && plans.is_empty() {
        line(
            streams.err,
            format_args!("compact-mock: --only matches no mock"),
        )?;
    }
    let mut targets: Vec<Target> = Vec::new();
    let mut errors: Vec<Error> = Vec::new();
    for plan in &plans {
        match output::target(plan, paths) {
            Ok(target) => targets.push(target),
            Err(error) => errors.push(error.into()),
        }
    }
    let produced = produced(
        &config,
        &analysis,
        &targets,
        dir.as_deref(),
        names.is_empty() && selection.only.is_empty(),
    );
    let own_plan = match own::plan(&produced, paths) {
        Ok(own_plan) => own_plan,
        Err(found) => {
            errors.extend(found.into_iter().map(Error::from));
            own::OwnPlan::default()
        }
    };
    if !errors.is_empty() {
        return Err(fail(&errors, streams.err));
    }
    for note in &own_plan.notes {
        line(streams.err, format_args!("compact-mock: {note}"))?;
    }

    let outcome = own::execute(&own_plan, &targets, paths, &mut |_| Ok(()));
    let done = match outcome {
        Ok(done) => done,
        Err(error) => return Err(fail(&[error.into()], streams.err)),
    };
    let mut printed = Ok(());
    let mut written = 0;
    for (shown, what) in &done.targets {
        let verb = match what {
            Written::Wrote => {
                written += 1;
                "wrote"
            }
            Written::Unchanged => "unchanged",
        };
        if printed.is_ok() {
            printed = writeln!(streams.out, "{verb} {shown}");
        }
    }
    for shown in &done.removed {
        if printed.is_ok() {
            printed = writeln!(streams.out, "removed {shown}");
        }
    }
    if let Err(source) = printed.and_then(|()| streams.out.flush()) {
        return Err(fail(&[OutputError::Stdout { source }.into()], streams.err));
    }
    line(
        streams.err,
        format_args!(
            "compact-mock: {}, {written} written, {} unchanged, {} removed.",
            count(targets.len()),
            targets.len() - written,
            done.removed.len()
        ),
    )?;
    Ok(plans)
}

/// Each error as `compact-mock: <error>` plus `  caused by: <source>` lines, then a count
/// when there is more than one.
/// # Errors
/// [`Halt::Stderr`] at the first failed write.
pub fn report(errors: &[&Error], err: &mut dyn Write) -> Result<(), Halt> {
    for error in errors {
        line(err, format_args!("compact-mock: {error}"))?;
        let mut cause = std::error::Error::source(*error);
        while let Some(inner) = cause {
            line(err, format_args!("  caused by: {inner}"))?;
            cause = inner.source();
        }
    }
    if errors.len() > 1 {
        line(
            err,
            format_args!("compact-mock: {} errors; nothing written.", errors.len()),
        )?;
    }
    Ok(())
}

/// Reports `errors`: [`Halt::Exit`] with [`EXIT_ERROR`], or [`Halt::Stderr`].
fn fail(errors: &[Error], err: &mut dyn Write) -> Halt {
    match report(&errors.iter().collect::<Vec<_>>(), err) {
        Ok(()) => Halt::Exit(EXIT_ERROR),
        Err(halt) => halt,
    }
}

fn line(err: &mut dyn Write, text: fmt::Arguments<'_>) -> Result<(), Halt> {
    writeln!(err, "{text}").map_err(Halt::Stderr)
}

fn load(selection: &Selection, paths: &Paths) -> Result<Config, Vec<Error>> {
    let config_path = match &selection.config {
        Some(path) => path.clone(),
        None => config::discover(&paths.cwd).ok_or_else(|| {
            vec![Error::from(ConfigError::NotFound {
                cwd: paths.cwd.display().to_string(),
            })]
        })?,
    };
    config::load(&config_path, paths)
}

/// What the run writes, what the full expansion produces per directory, and where
/// deletion is allowed.
fn produced(
    config: &Config,
    analysis: &Analysis,
    targets: &[Target],
    dir: Option<&Path>,
    delete: bool,
) -> Produced {
    let mut written: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
    for target in targets {
        written
            .entry(target.artifacts.clone())
            .or_default()
            .insert(target.name.clone());
    }
    let mut expansion: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
    let mut unsure: BTreeSet<PathBuf> = BTreeSet::new();
    for module in &analysis.modules {
        match &module.status {
            Status::Mocks {
                names,
                artifacts,
                errors,
                ..
            } => {
                expansion
                    .entry(artifacts.clone())
                    .or_default()
                    .extend(names.iter().cloned());
                if !errors.is_empty() {
                    unsure.insert(artifacts.clone());
                }
            }
            Status::Failed(_) => {
                unsure.insert(config.artifacts_dir(&module.module));
            }
            _ => {}
        }
    }
    let examine = delete.then(|| match dir {
        None => Some(config.src.clone()),
        Some(dir) if dir.starts_with(&config.src) => Some(dir.to_owned()),
        Some(dir) if config.src.starts_with(dir) => Some(config.src.clone()),
        Some(_) => None,
    });
    Produced {
        src: config.src.clone(),
        test_tail: config.test_tail.clone(),
        written,
        expansion,
        unsure,
        examine: examine.flatten(),
    }
}

/// Why `--dir` selects nothing to write: it lies outside `src` and does not contain it,
/// or it reaches `src` only through a symlink.
fn dir_note(dir: &Path, src: &Path, paths: &Paths) -> Option<String> {
    let shown = paths.show(dir);
    let src_shown = paths.show(src);
    if dir.starts_with(src) {
        return own::linked_component(dir, src).map(|link| {
            format!(
                "--dir {shown} goes through the symlink {}; nothing written",
                paths.show(&link)
            )
        });
    }
    if src.starts_with(dir) {
        return None;
    }
    let linked = match (std::fs::canonicalize(dir), std::fs::canonicalize(src)) {
        (Ok(dir), Ok(src)) => dir.starts_with(&src) || src.starts_with(&dir),
        _ => false,
    };
    Some(if linked {
        format!(
            "--dir {shown} reaches [mock].src {src_shown} only through a symlink; pass a path under {src_shown}. Nothing written"
        )
    } else {
        format!("--dir {shown} is outside [mock].src {src_shown}; nothing written")
    })
}

fn count(mocks: usize) -> String {
    if mocks == 1 {
        "1 mock".to_owned()
    } else {
        format!("{mocks} mocks")
    }
}
