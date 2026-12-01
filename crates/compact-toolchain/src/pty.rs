//! One compile under a pseudo-terminal.
//!
//! The compiler prints its per-circuit progress rows only to a terminal, so `k` and
//! `rows` are read from a pty transcript.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::path::Path;

use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use thiserror::Error;

/// The compiler prints only as many circuit rows as the terminal has rows.
pub const ROWS: u16 = 500;

/// Wide enough to keep a progress row off the wrap.
pub const COLS: u16 = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    /// The exit code, `i32::MAX` when it does not fit.
    pub code: i32,
    /// The signal that killed the child; `code` is then 1.
    pub signal: Option<String>,
    /// stdout and stderr merged, lossy UTF-8.
    pub transcript: String,
}

#[derive(Debug, Error)]
pub enum PtyError {
    /// `openpty`, `spawn_command` or `try_clone_reader` failed.
    #[error("cannot run `{binary}` under a pty")]
    Spawn {
        binary: String,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync + 'static>,
    },
    /// Reading the transcript or waiting for the child failed.
    #[error("cannot read the output of `{binary}`")]
    Read {
        binary: String,
        #[source]
        source: io::Error,
    },
}

/// Runs `binary args...` under a [`ROWS`] x [`COLS`] pty in `cwd`, with
/// `TERM=xterm-256color` and `NO_COLOR` removed, reads the transcript to its end, then
/// waits for the child. `portable-pty` also sets `SHELL`, from the passwd entry when the
/// parent has none.
/// # Errors
/// [`PtyError::Spawn`] when the pty or the child cannot start; [`PtyError::Read`] when the
/// transcript or the exit status cannot be read.
pub fn run(binary: &OsStr, args: &[OsString], cwd: &Path) -> Result<Finished, PtyError> {
    let pty = native_pty_system();
    let pair = pty
        .openpty(PtySize {
            rows: ROWS,
            cols: COLS,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|cause| spawn_error(binary, cause))?;

    let mut command = CommandBuilder::new(binary);
    command.args(args);
    command.env("TERM", "xterm-256color");
    // Under `NO_COLOR` the compiler prints no progress rows, so nothing is measured.
    command.env_remove("NO_COLOR");
    command.cwd(cwd);

    let mut child = pair
        .slave
        .spawn_command(command)
        .map_err(|cause| spawn_error(binary, cause))?;
    drop(pair.slave);

    let mut reader = pair
        .master
        .try_clone_reader()
        .map_err(|cause| spawn_error(binary, cause))?;
    let mut raw = Vec::new();
    reader
        .read_to_end(&mut raw)
        .map_err(|source| read_error(binary, source))?;

    let status = child.wait().map_err(|source| read_error(binary, source))?;
    drop(pair.master);

    Ok(Finished {
        code: i32::try_from(status.exit_code()).unwrap_or(i32::MAX),
        signal: status.signal().map(str::to_owned),
        transcript: String::from_utf8_lossy(&raw).into_owned(),
    })
}

fn spawn_error(binary: &OsStr, cause: anyhow::Error) -> PtyError {
    PtyError::Spawn {
        binary: binary.to_string_lossy().into_owned(),
        source: cause.into(),
    }
}

fn read_error(binary: &OsStr, source: io::Error) -> PtyError {
    PtyError::Read {
        binary: binary.to_string_lossy().into_owned(),
        source,
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::{PtyError, run};
    use std::ffi::{OsStr, OsString};

    fn shell(script: &str) -> Vec<OsString> {
        vec![OsString::from("-c"), OsString::from(script)]
    }

    #[test]
    fn the_child_sees_a_500_by_200_terminal_and_its_exit_code_is_kept() {
        let cwd = tempfile::tempdir().expect("a temporary directory is available");

        let finished = run(OsStr::new("sh"), &shell("stty size; exit 3"), cwd.path())
            .expect("sh runs under a pty");

        assert_eq!(finished.code, 3);
        assert_eq!(finished.signal, None);
        assert!(finished.transcript.contains("500 200"), "{finished:?}");
    }

    #[test]
    fn term_is_set_and_no_color_is_removed() {
        let cwd = tempfile::tempdir().expect("a temporary directory is available");

        let finished = run(
            OsStr::new("sh"),
            &shell("printf '%s/%s' \"$TERM\" \"${NO_COLOR-unset}\""),
            cwd.path(),
        )
        .expect("sh runs under a pty");

        assert_eq!(finished.code, 0);
        assert!(
            finished.transcript.contains("xterm-256color/unset"),
            "{finished:?}"
        );
    }

    #[test]
    fn the_child_runs_in_the_given_directory() {
        let cwd = tempfile::tempdir().expect("a temporary directory is available");
        std::fs::write(cwd.path().join("marker"), "here").expect("the marker is writable");

        let finished =
            run(OsStr::new("sh"), &shell("cat marker"), cwd.path()).expect("sh runs under a pty");

        assert!(finished.transcript.contains("here"), "{finished:?}");
    }

    #[test]
    fn a_missing_binary_is_a_spawn_error_naming_it() {
        let cwd = tempfile::tempdir().expect("a temporary directory is available");
        let missing = cwd.path().join("no/compact");

        let error = run(missing.as_os_str(), &[], cwd.path()).expect_err("nothing to run");

        assert!(
            matches!(error, PtyError::Spawn { ref binary, .. } if binary.ends_with("no/compact")),
            "{error}"
        );
    }
}
