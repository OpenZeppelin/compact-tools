//! `build`: compiles each generated mock with the `compact` toolchain.

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::process::{Command, Stdio};

use compact_toolchain::command::{SKIP_ZK_FLAG, compile_argv};

use crate::config::Paths;
use crate::error::BuildError;
use crate::plan::MockPlan;

/// Whether `SKIP_ZK` asks for `--skip-zk`, as `compact-compiler` reads it.
pub use compact_toolchain::command::skip_zk_from_env;

/// Env var naming the `compact` executable.
pub const COMPACT_BIN_ENV: &str = "COMPACT_MOCK_COMPACT_BIN";

/// How to run `compact compile`.
#[derive(Clone, Debug)]
pub struct Options {
    /// `+<VERSION>`, without the `+`.
    pub version: Option<String>,
    pub skip_zk: bool,
    pub compact_bin: OsString,
    /// Passed through before the paths.
    pub extra: Vec<String>,
}

/// The arguments after the executable: `compile [+<V>] [--skip-zk] [<extra>...] <src> <out>`.
#[must_use]
pub fn arguments(plan: &MockPlan, options: &Options, paths: &Paths) -> Vec<OsString> {
    let mut flags: Vec<&str> = Vec::with_capacity(options.extra.len() + 1);
    if options.skip_zk {
        flags.push(SKIP_ZK_FLAG);
    }
    flags.extend(options.extra.iter().map(String::as_str));
    compile_argv(
        options.version.as_deref(),
        &flags,
        OsStr::new(&paths.show(&plan.path)),
        OsStr::new(&paths.show(&plan.artifacts.join(&plan.name))),
    )
}

/// Compiles one mock into `<artifacts>/<name>/`. compactc's stderr streams through; its
/// stdout is copied to stderr on failure only.
/// # Errors
/// Returns [`BuildError::CannotRun`] when the executable does not start, and
/// [`BuildError::Failed`] when it exits non-zero.
pub fn compile(plan: &MockPlan, options: &Options, paths: &Paths) -> Result<(), BuildError> {
    let output = Command::new(&options.compact_bin)
        .args(arguments(plan, options, paths))
        .stderr(Stdio::inherit())
        .output()
        .map_err(|source| BuildError::CannotRun {
            bin: options.compact_bin.to_string_lossy().into_owned(),
            source,
        })?;
    if output.status.success() {
        return Ok(());
    }
    let mut stderr = std::io::stderr().lock();
    // A failed copy leaves the failure message, which still prints.
    let _ = stderr.write_all(&output.stdout);
    Err(BuildError::Failed {
        path: paths.show(&plan.path),
        code: output
            .status
            .code()
            .map_or_else(|| "signal".to_owned(), |code| code.to_string()),
    })
}
