//! Errors that stop a run before any spec file runs.

use std::path::PathBuf;

use thiserror::Error;

/// Why [`run`](crate::run) could not start. A failing spec is never an `Error`: it is a
/// result in the report.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// A directory option is relative.
    #[error("{} is not an absolute path", path.display())]
    Relative {
        /// The path as given.
        path: PathBuf,
    },
    /// The test root cannot be listed.
    #[error("cannot read the test root {}", path.display())]
    Root {
        /// The root.
        path: PathBuf,
        /// What the OS said.
        #[source]
        source: std::io::Error,
    },
    /// `compact.toml` cannot be read.
    #[error("cannot read config {}", path.display())]
    ConfigRead {
        /// The file.
        path: PathBuf,
        /// What the OS said.
        #[source]
        source: std::io::Error,
    },
    /// `compact.toml` is not valid TOML, or its `[test]` table has an unknown key or a
    /// value of the wrong type.
    #[error("cannot parse config {}", path.display())]
    ConfigParse {
        /// The file.
        path: PathBuf,
        /// The key and line `toml` names.
        #[source]
        source: Box<toml::de::Error>,
    },
    /// A `[test]` value is out of range or malformed.
    #[error("config {}: {reason}", path.display())]
    ConfigInvalid {
        /// The file.
        path: PathBuf,
        /// What is wrong.
        reason: String,
    },
    /// A [`RunOptions::redirects`](crate::RunOptions) directory is missing or not a
    /// directory.
    #[error("cannot redirect from {}", path.display())]
    Redirect {
        /// The directory as given.
        path: PathBuf,
        /// What the OS said.
        #[source]
        source: std::io::Error,
    },
    /// The built-in simulator cannot be served: a source does not parse or needs more
    /// than type erasure.
    #[error("cannot serve the built-in @openzeppelin/compact-simulator")]
    Simulator(#[source] compact_simulate::Error),
    /// A glob does not compile.
    #[error("invalid glob \"{glob}\"")]
    Glob {
        /// The glob as given.
        glob: String,
        /// Why it does not compile.
        #[source]
        source: globset::Error,
    },
}
