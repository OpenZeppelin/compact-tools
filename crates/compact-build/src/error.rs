//! Exit codes and the one-line rendering of an error chain.

use crate::args::ArgsError;

/// A compile or `tsc` ran and failed.
pub const EXIT_FAILED: u8 = 1;

/// Usage, config, IO or a missing toolchain.
pub const EXIT_ERROR: u8 = 2;

/// The only source of the process exit code. Match every variant by name; a wildcard arm
/// would hide a new error.
pub trait ExitCode {
    fn exit_code(&self) -> u8;
}

impl ExitCode for ArgsError {
    fn exit_code(&self) -> u8 {
        match self {
            Self::MissingValue(_) | Self::CopyMissingValue | Self::NotUtf8 { .. } => EXIT_ERROR,
        }
    }
}

/// The error's text, then each source's text, joined by `: `. A source whose text the
/// chain already ends with is skipped.
#[must_use]
pub fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(inner) = cause {
        let part = inner.to_string();
        if !text.ends_with(&part) {
            text.push_str(": ");
            text.push_str(&part);
        }
        cause = inner.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{EXIT_ERROR, ExitCode, chain};
    use crate::args::{ArgsError, ValueFlag};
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

    #[test]
    fn chain_joins_each_source() {
        let error = Outer(io::Error::other("inner"));

        assert_eq!(chain(&error), "outer: inner");
    }

    #[test]
    fn chain_skips_a_source_the_text_already_ends_with() {
        let error = Repeats(io::Error::other("inner"));

        assert_eq!(chain(&error), "outer: inner");
    }
}
