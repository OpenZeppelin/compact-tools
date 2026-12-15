//! `compact-compiler` and `compact-builder` for Compact projects.
//!
//! [`cli`] is each binary minus `main`. [`args`] is their argv grammar, [`env`](mod@env) the one
//! snapshot of the environment they read, and [`ui`] their output streams. [`validate`]
//! runs the version calls, [`discover`] finds the sources, and [`compile`] compiles each
//! one under a pty; [`display`] cleans a failed compile's output. [`mock`] reads the
//! `[mock]` table of `compact.toml` and runs `compact-mock build` first. [`builder`]
//! orders the `compact-builder` steps, [`steps`] runs them, and [`fnmatch`] is their copy
//! filter. [`node_path`] reproduces the Node path rules the paths are built with.
//! [`error`] maps every error to its exit code.
//!
//! Reads no process state: env and cwd arrive through [`env::Env`] and the `cwd` argument,
//! and nothing here exits the process. The version calls and the in-process mock build
//! still run in the process cwd, so a caller passes that as `cwd`. Spawns only the compiler, `tsc` and
//! `COMPACT_MOCK_BINARY`, each as argv with no shell.

#![forbid(unsafe_code)]

pub mod args;
pub mod builder;
pub mod cli;
pub mod compile;
pub mod discover;
pub mod display;
pub mod env;
pub mod error;
pub mod fnmatch;
pub mod mock;
pub mod node_path;
pub mod steps;
pub mod ui;
pub mod validate;
