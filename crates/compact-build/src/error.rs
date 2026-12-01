//! The compile errors, every exit code, and the one-line rendering of an error chain.

use std::io;

use compact_toolchain::circuit_info::CircuitInfoError;
use compact_toolchain::pty::PtyError;
use thiserror::Error;

use crate::args::ArgsError;
use crate::mock::TomlError;
use crate::steps::StepError;

/// Why a `compact-builder` run stopped.
#[derive(Debug, Error)]
pub enum BuilderError {
    #[error(transparent)]
    Args(#[from] ArgsError),
    #[error(transparent)]
    Toml(#[from] TomlError),
    #[error(transparent)]
    Compile(#[from] CompileError),
    #[error(transparent)]
    Step(#[from] StepError),
}

/// Why one file's compile failed.
#[derive(Debug, Error)]
pub enum CompileCause {
    /// `code` is `None` when a signal ended the compiler.
    #[error("compact exited with code {}", code.map_or_else(|| "null".to_owned(), |code| code.to_string()))]
    Exited { code: Option<i32> },
    #[error(transparent)]
    CannotRun(PtyError),
    /// The compiler is never called for such a file.
    #[error("the file name is not valid UTF-8")]
    NotUtf8,
}

/// Why a compile run stopped. Exit 1 only for a compile that ran and failed, or a source
/// whose name is not UTF-8.
#[derive(Debug, Error)]
pub enum CompileError {
    #[error("'compact' CLI not found in PATH. Please install the Compact developer tools.")]
    CliNotFound,
    /// `detail` is the call's stderr as printed, or why it could not start.
    #[error("Command failed: {command}\n{detail}")]
    VersionCall { command: String, detail: String },
    #[error("Target directory {search_dir} does not exist")]
    DirectoryNotFound { search_dir: String },
    #[error("Failed to compile {file}")]
    Compilation {
        file: String,
        #[source]
        cause: CompileCause,
    },
    #[error(transparent)]
    CircuitInfo(#[from] CircuitInfoError),
    #[error("cannot read {what}")]
    Io {
        what: String,
        #[source]
        source: io::Error,
    },
}

/// A compile, a mock compile or `tsc` ran and failed.
pub const EXIT_FAILED: u8 = 1;

/// Usage, config, IO or a missing toolchain.
pub const EXIT_ERROR: u8 = 2;

/// The only source of the process exit code. Match every variant by name; a wildcard arm
/// would hide a new error.
pub trait ToExitCode {
    fn exit_code(&self) -> u8;
}

impl ToExitCode for ArgsError {
    fn exit_code(&self) -> u8 {
        match self {
            Self::MissingValue(_) | Self::CopyMissingValue | Self::NotUtf8 { .. } => EXIT_ERROR,
        }
    }
}

impl ToExitCode for BuilderError {
    fn exit_code(&self) -> u8 {
        match self {
            Self::Args(error) => error.exit_code(),
            Self::Toml(error) => error.exit_code(),
            Self::Compile(error) => error.exit_code(),
            Self::Step(error) => error.exit_code(),
        }
    }
}

impl ToExitCode for CompileError {
    fn exit_code(&self) -> u8 {
        match self {
            Self::Compilation {
                cause: CompileCause::Exited { .. } | CompileCause::NotUtf8,
                ..
            } => EXIT_FAILED,
            Self::Compilation {
                cause: CompileCause::CannotRun(_),
                ..
            }
            | Self::CliNotFound
            | Self::VersionCall { .. }
            | Self::DirectoryNotFound { .. }
            | Self::CircuitInfo(_)
            | Self::Io { .. } => EXIT_ERROR,
        }
    }
}

/// The error's text, then each source's text, joined by `: `.
#[must_use]
pub fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(inner) = cause {
        text.push_str(": ");
        text.push_str(&inner.to_string());
        cause = inner.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{
        BuilderError, CompileCause, CompileError, EXIT_ERROR, EXIT_FAILED, ToExitCode, chain,
    };
    use crate::args::{ArgsError, ValueFlag};
    use crate::mock::TomlError;
    use crate::steps::StepError;
    use compact_toolchain::circuit_info::CircuitInfoError;
    use compact_toolchain::pty::PtyError;
    use std::io;

    #[derive(Debug, thiserror::Error)]
    #[error("outer")]
    struct Outer(#[source] io::Error);

    #[derive(Debug, thiserror::Error)]
    #[error("outer: {0}")]
    struct Repeats(#[source] io::Error);

    #[test]
    fn every_args_error_exits_two() {
        let errors = [
            ArgsError::MissingValue(ValueFlag::Dir),
            ArgsError::CopyMissingValue,
            ArgsError::NotUtf8 {
                lossy: String::new(),
            },
        ];
        for error in errors {
            assert_eq!(error.exit_code(), EXIT_ERROR, "{error}");
        }
    }

    fn compilation(cause: CompileCause) -> CompileError {
        CompileError::Compilation {
            file: "A.compact".to_owned(),
            cause,
        }
    }

    fn pty_error() -> PtyError {
        PtyError::Read {
            binary: "compact".to_owned(),
            source: io::Error::other("gone"),
        }
    }

    #[test]
    fn every_compile_error_maps_to_its_documented_exit_code() {
        let cases = [
            (
                compilation(CompileCause::Exited { code: Some(3) }),
                EXIT_FAILED,
            ),
            (
                compilation(CompileCause::Exited { code: None }),
                EXIT_FAILED,
            ),
            (
                compilation(CompileCause::CannotRun(pty_error())),
                EXIT_ERROR,
            ),
            (compilation(CompileCause::NotUtf8), EXIT_FAILED),
            (CompileError::CliNotFound, EXIT_ERROR),
            (
                CompileError::VersionCall {
                    command: String::new(),
                    detail: String::new(),
                },
                EXIT_ERROR,
            ),
            (
                CompileError::DirectoryNotFound {
                    search_dir: String::new(),
                },
                EXIT_ERROR,
            ),
            (
                CompileError::CircuitInfo(CircuitInfoError::Write {
                    path: "x".into(),
                    source: io::Error::other("full"),
                }),
                EXIT_ERROR,
            ),
            (
                CompileError::Io {
                    what: "cwd".to_owned(),
                    source: io::Error::other("gone"),
                },
                EXIT_ERROR,
            ),
        ];
        for (error, code) in cases {
            assert_eq!(error.exit_code(), code, "{error}");
        }
    }

    #[test]
    fn every_step_error_maps_to_its_documented_exit_code() {
        let gone = || io::Error::other("gone");
        let cases = [
            (
                StepError::TscFailed {
                    code: None,
                    stdout: String::new(),
                    stderr: String::new(),
                },
                EXIT_FAILED,
            ),
            (StepError::Clean { source: gone() }, EXIT_ERROR),
            (StepError::TscSpawn { source: gone() }, EXIT_ERROR),
            (StepError::ReadDist { source: gone() }, EXIT_ERROR),
            (
                StepError::RemoveWitnesses {
                    path: "w".into(),
                    source: gone(),
                },
                EXIT_ERROR,
            ),
            (
                StepError::CopyCompact {
                    from: "a".into(),
                    to: "b".into(),
                    source: gone(),
                    skipped: String::new(),
                },
                EXIT_ERROR,
            ),
            (
                StepError::Escape {
                    path: "../x".to_owned(),
                },
                EXIT_ERROR,
            ),
        ];
        for (error, code) in cases {
            assert_eq!(error.exit_code(), code, "{error}");
            assert_eq!(BuilderError::Step(error).exit_code(), code);
        }
        assert_eq!(
            BuilderError::Compile(compilation(CompileCause::Exited { code: Some(1) })).exit_code(),
            EXIT_FAILED
        );
        assert_eq!(
            BuilderError::Args(ArgsError::CopyMissingValue).exit_code(),
            EXIT_ERROR
        );
        assert_eq!(
            BuilderError::Toml(TomlError {
                path: "c".into(),
                reason: String::new(),
            })
            .exit_code(),
            EXIT_ERROR
        );
    }

    #[test]
    fn compile_cause_renders_null_for_a_signal() {
        assert_eq!(
            chain(&compilation(CompileCause::Exited { code: None })),
            "Failed to compile A.compact: compact exited with code null"
        );
        assert_eq!(
            chain(&compilation(CompileCause::Exited { code: Some(3) })),
            "Failed to compile A.compact: compact exited with code 3"
        );
    }

    #[test]
    fn a_pty_failure_chains_its_cause_once() {
        assert_eq!(
            chain(&compilation(CompileCause::CannotRun(pty_error()))),
            "Failed to compile A.compact: cannot read the output of `compact`: gone"
        );
    }

    #[test]
    fn a_version_call_ends_its_command_line_and_keeps_stderr_as_node_does() {
        let error = |detail: &str| CompileError::VersionCall {
            command: "compact --version".to_owned(),
            detail: detail.to_owned(),
        };

        assert_eq!(error("").to_string(), "Command failed: compact --version\n");
        assert_eq!(
            error("bad\n").to_string(),
            "Command failed: compact --version\nbad\n"
        );
    }

    #[test]
    fn a_failed_tsc_ends_its_command_line_and_keeps_stderr_as_node_does() {
        let error = |stderr: &str| StepError::TscFailed {
            code: Some(2),
            stdout: String::new(),
            stderr: stderr.to_owned(),
        };

        assert_eq!(
            error("").to_string(),
            "Command failed: tsc --project tsconfig.build.json\n"
        );
        assert_eq!(
            error("bad\n").to_string(),
            "Command failed: tsc --project tsconfig.build.json\nbad\n"
        );
    }

    #[test]
    fn chain_joins_each_source() {
        let error = Outer(io::Error::other("inner"));

        assert_eq!(chain(&error), "outer: inner");
    }

    #[test]
    fn chain_prints_every_source_even_one_the_text_ends_with() {
        let error = Repeats(io::Error::other("inner"));

        assert_eq!(chain(&error), "outer: inner: inner");
    }

    #[test]
    fn a_compilation_error_displays_without_its_cause() {
        let error = compilation(CompileCause::Exited { code: Some(3) });

        assert_eq!(error.to_string(), "Failed to compile A.compact");
    }
}
