//! `compact-compiler` and `compact-builder` for Compact projects.
//!
//! [`args`] is the argv grammar of both binaries, [`env`] the one snapshot of the
//! environment they read, and [`ui`] their output streams. [`node_path`] reproduces the
//! Node path rules the paths are built with. [`error`] maps every error to its exit code.
//!
//! Reads no process state: env and cwd arrive through [`env::Env`] and the `cwd` argument,
//! and nothing here exits the process.

#![forbid(unsafe_code)]

pub mod args;
pub mod env;
pub mod error;
pub mod node_path;
pub mod ui;
