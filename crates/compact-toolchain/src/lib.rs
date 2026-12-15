//! Compiler-spawning code shared by the Compact tools.
//!
//! [`command`] names the `compact` binary, reads `SKIP_ZK` and assembles `compact compile`
//! argv. [`pty`] runs one compile under a pseudo-terminal, [`transcript`] cleans its output
//! and parses the progress rows, and [`circuit_info`] reads and writes `circuit-info.json`.
//! [`glob`] is the compact-compiler file glob.

#![forbid(unsafe_code)]

pub mod circuit_info;
pub mod command;
pub mod glob;
pub mod pty;
pub mod transcript;
