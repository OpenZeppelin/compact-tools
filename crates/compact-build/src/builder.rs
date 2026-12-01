//! `compact-builder`: the compile, then the steps that assemble `dist/`.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::args::BuilderOptions;
use crate::compile::Compiler;
use crate::error::{BuilderError, chain};
use crate::steps::{self, CopyFilters, StepError, StepOutput};
use crate::ui::{Tone, Ui};

/// The dist copy's excludes when neither `--exclude` nor `--only` was given.
pub const DEFAULT_COPY_EXCLUDES: [&str; 2] = ["Mock*", "*.mock.compact"];

/// One step after the compile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Runs after the compile, so `--out dist --clean-dist` deletes the fresh artifacts;
    /// kept on purpose.
    CleanDist,
    CompileTypeScript,
    /// Reads `<src>/artifacts`, never `--out`, and never fails; kept on purpose.
    CopyArtifacts,
    RemoveWitnesses,
    /// Walks all of `<src>`, ignoring `--dir`; the flat copy also ignores every copy error.
    /// Kept on purpose.
    CopyCompact {
        hierarchical: bool,
    },
    CopyExtra,
}

impl Step {
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::CleanDist => "Cleaning dist directory",
            Self::CompileTypeScript => "Compiling TypeScript",
            Self::CopyArtifacts => "Copying artifacts",
            Self::RemoveWitnesses => "Removing witness directories from dist",
            Self::CopyCompact {
                hierarchical: false,
            } => "Copying .compact files",
            Self::CopyCompact { hierarchical: true } => {
                "Copying .compact files (preserving structure)"
            }
            Self::CopyExtra => "Copying additional files to dist",
        }
    }
}

pub struct Builder {
    options: BuilderOptions,
    binary: OsString,
    cwd: PathBuf,
}

impl Builder {
    /// Every relative path in `options`, and `dist`, resolves against `cwd`.
    #[must_use]
    pub fn new(options: BuilderOptions, binary: OsString, cwd: PathBuf) -> Self {
        Self {
            options,
            binary,
            cwd,
        }
    }

    /// Fixed order; witness removal runs after tsc so it also strips tsc output.
    #[must_use]
    pub fn steps(&self) -> Vec<Step> {
        let mut steps = Vec::with_capacity(6);
        if self.options.clean_dist {
            steps.push(Step::CleanDist);
        }
        steps.extend([
            Step::CompileTypeScript,
            Step::CopyArtifacts,
            Step::RemoveWitnesses,
            Step::CopyCompact {
                hierarchical: self.options.compiler.hierarchical,
            },
        ]);
        if !self.options.copy.is_empty() {
            steps.push(Step::CopyExtra);
        }
        steps
    }

    /// Compiles with the user excludes plus the `[mock]` excludes, then runs each step.
    /// Steps run only after a successful compile; a failed compile leaves dist as it was.
    /// # Errors
    /// [`BuilderError::Compile`], or the first [`BuilderError::Step`].
    pub fn build(&self, ui: &mut Ui<'_>) -> Result<(), BuilderError> {
        let mut compiler = self.options.compiler.clone();
        let mut exclude = compiler.exclude.take().unwrap_or_default();
        exclude.extend(self.options.always_exclude.iter().cloned());
        compiler.exclude = Some(exclude);
        Compiler::new(compiler, self.binary.clone(), self.cwd.clone()).compile(ui)?;

        let steps = self.steps();
        for (index, step) in steps.iter().enumerate() {
            let label = format!("[BUILD] [{}/{}] {}", index + 1, steps.len(), step.message());
            ui.start(&label, Tone::Plain);
            match self.run(*step) {
                Ok(output) => {
                    ui.succeed(&label, Tone::Plain);
                    ui.block(&output.stdout, Tone::Cyan);
                    ui.block(&output.stderr, Tone::Yellow);
                }
                Err(error) => {
                    ui.fail(&label, Tone::Plain);
                    let (stdout, stderr) = match &error {
                        StepError::TscFailed { stdout, stderr, .. } => {
                            (stdout.as_str(), stderr.as_str())
                        }
                        StepError::CopyCompact { skipped, .. } => ("", skipped.as_str()),
                        StepError::Clean { .. }
                        | StepError::TscSpawn { .. }
                        | StepError::ReadDist { .. }
                        | StepError::RemoveWitnesses { .. }
                        | StepError::Escape { .. } => ("", ""),
                    };
                    ui.block(stdout, Tone::Cyan);
                    ui.block(stderr, Tone::Red);
                    ui.eprint(
                        &format!("[BUILD] ❌ Build failed: {}", chain(&error)),
                        Tone::Red,
                    );
                    return Err(error.into());
                }
            }
        }
        Ok(())
    }

    fn run(&self, step: Step) -> Result<StepOutput, StepError> {
        let cwd = &self.cwd;
        let src = &self.options.compiler.src;
        match step {
            Step::CleanDist => steps::clean_dist(cwd),
            Step::CompileTypeScript => steps::compile_typescript(cwd),
            Step::CopyArtifacts => Ok(steps::copy_artifacts(cwd, src)),
            Step::RemoveWitnesses => steps::remove_witnesses(cwd),
            Step::CopyCompact {
                hierarchical: false,
            } => Ok(steps::copy_compact_flat(
                cwd,
                src,
                &copy_filters(&self.options),
            )),
            Step::CopyCompact { hierarchical: true } => {
                steps::copy_compact_hierarchical(cwd, src, &copy_filters(&self.options))
            }
            Step::CopyExtra => Ok(steps::copy_extra(cwd, &self.options.copy)),
        }
    }
}

/// The dist copy filters: `--only` as includes; the user excludes when given, else none
/// with `--only`, else [`DEFAULT_COPY_EXCLUDES`]; then the `[mock]` excludes.
#[must_use]
pub fn copy_filters(options: &BuilderOptions) -> CopyFilters {
    let compiler = &options.compiler;
    let mut excludes = match &compiler.exclude {
        Some(exclude) => exclude.clone(),
        None if !compiler.only.is_empty() => Vec::new(),
        None => DEFAULT_COPY_EXCLUDES.map(str::to_owned).to_vec(),
    };
    excludes.extend(options.always_exclude.iter().cloned());
    CopyFilters {
        includes: compiler.only.clone(),
        excludes,
    }
}

#[cfg(test)]
mod tests {
    use super::{Builder, Step, copy_filters};
    use crate::args::{BuilderOptions, CompilerOptions};
    use std::ffi::OsString;
    use std::path::PathBuf;

    fn builder(clean_dist: bool, copy: bool, hierarchical: bool) -> Builder {
        let options = BuilderOptions {
            compiler: CompilerOptions {
                hierarchical,
                ..CompilerOptions::default()
            },
            clean_dist,
            copy: if copy {
                vec!["a".to_owned()]
            } else {
                Vec::new()
            },
            always_exclude: Vec::new(),
        };
        Builder::new(
            options,
            OsString::from("compact"),
            PathBuf::from("/nowhere"),
        )
    }

    #[test]
    fn steps_follow_the_fixed_order_for_every_option_combination() {
        for clean_dist in [false, true] {
            for copy in [false, true] {
                for hierarchical in [false, true] {
                    let mut expected = Vec::new();
                    if clean_dist {
                        expected.push(Step::CleanDist);
                    }
                    expected.extend([
                        Step::CompileTypeScript,
                        Step::CopyArtifacts,
                        Step::RemoveWitnesses,
                        Step::CopyCompact { hierarchical },
                    ]);
                    if copy {
                        expected.push(Step::CopyExtra);
                    }

                    assert_eq!(builder(clean_dist, copy, hierarchical).steps(), expected);
                }
            }
        }
    }

    #[test]
    fn copy_filters_follow_the_default_exclude_rules() {
        let filters = |exclude: Option<&[&str]>, only: &[&str]| {
            let options = BuilderOptions {
                compiler: CompilerOptions {
                    exclude: exclude.map(|globs| globs.iter().map(|&g| g.to_owned()).collect()),
                    only: only.iter().map(|&g| g.to_owned()).collect(),
                    ..CompilerOptions::default()
                },
                always_exclude: vec!["*.fragment.compact".to_owned()],
                ..BuilderOptions::default()
            };
            let filters = copy_filters(&options);
            (filters.includes, filters.excludes)
        };

        assert_eq!(
            filters(None, &[]),
            (
                vec![],
                vec![
                    "Mock*".to_owned(),
                    "*.mock.compact".to_owned(),
                    "*.fragment.compact".to_owned()
                ]
            )
        );
        assert_eq!(
            filters(None, &["A*"]),
            (vec!["A*".to_owned()], vec!["*.fragment.compact".to_owned()])
        );
        assert_eq!(
            filters(Some(&["x"]), &[]),
            (
                vec![],
                vec!["x".to_owned(), "*.fragment.compact".to_owned()]
            )
        );
        assert_eq!(
            filters(Some(&[]), &[]),
            (vec![], vec!["*.fragment.compact".to_owned()])
        );
    }

    #[test]
    fn step_messages_match_the_typescript_steps() {
        let messages: Vec<&str> = [
            Step::CleanDist,
            Step::CompileTypeScript,
            Step::CopyArtifacts,
            Step::RemoveWitnesses,
            Step::CopyCompact {
                hierarchical: false,
            },
            Step::CopyCompact { hierarchical: true },
            Step::CopyExtra,
        ]
        .into_iter()
        .map(Step::message)
        .collect();

        assert_eq!(
            messages,
            [
                "Cleaning dist directory",
                "Compiling TypeScript",
                "Copying artifacts",
                "Removing witness directories from dist",
                "Copying .compact files",
                "Copying .compact files (preserving structure)",
                "Copying additional files to dist",
            ]
        );
    }
}
