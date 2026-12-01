//! The version calls that run before any compile.

use std::ffi::{OsStr, OsString};
use std::process::{Command, Output, Stdio};

use crate::error::CompileError;

/// What the version calls report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvInfo {
    /// `compact --version`, trimmed.
    pub dev_tools: String,
    /// `compact compile [+<version>] --version`, trimmed.
    pub toolchain: String,
}

/// Three calls in fixed order; only the first one's failure means the CLI is missing. A
/// signal-killed child fails: test `status.success()`, never `code().unwrap_or(0)`.
/// # Errors
/// [`CompileError::CliNotFound`] for call 1, [`CompileError::VersionCall`] for call 2 or 3.
pub fn validate(binary: &OsStr, version: Option<&str>) -> Result<EnvInfo, CompileError> {
    let probe = run(binary, &[OsString::from("--version")]);
    if !probe.is_ok_and(|output| output.status.success()) {
        return Err(CompileError::CliNotFound);
    }
    let dev_tools = version_call(binary, &[OsString::from("--version")])?;
    let mut toolchain_args = vec![OsString::from("compile")];
    if let Some(version) = version {
        toolchain_args.push(OsString::from(format!("+{version}")));
    }
    toolchain_args.push(OsString::from("--version"));
    let toolchain = version_call(binary, &toolchain_args)?;
    Ok(EnvInfo {
        dev_tools,
        toolchain,
    })
}

/// The trimmed stdout of a successful call.
fn version_call(binary: &OsStr, args: &[OsString]) -> Result<String, CompileError> {
    let failed = |detail: String| CompileError::VersionCall {
        command: command_text(binary, args),
        detail,
    };
    let output = run(binary, args).map_err(|error| failed(error.to_string()))?;
    if !output.status.success() {
        return Err(failed(
            String::from_utf8_lossy(&output.stderr)
                .trim_end()
                .to_owned(),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn run(binary: &OsStr, args: &[OsString]) -> std::io::Result<Output> {
    Command::new(binary)
        .args(args)
        .stdin(Stdio::null())
        .output()
}

/// The command as Node's `Command failed:` message spells it.
fn command_text(binary: &OsStr, args: &[OsString]) -> String {
    std::iter::once(binary)
        .chain(args.iter().map(OsString::as_os_str))
        .map(OsStr::to_string_lossy)
        .collect::<Vec<_>>()
        .join(" ")
}
