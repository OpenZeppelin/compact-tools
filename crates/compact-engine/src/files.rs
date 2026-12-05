//! The read-only file ops behind the `node:fs` shim.
//!
//! Every op takes an absolute path: the shim resolves relative paths against the
//! configured `process.cwd()`, so the host process's cwd is never read. Failures carry
//! Node's errno code (`ENOENT`, `EISDIR`, ...) as `code`; reading a FIFO, a socket or a
//! device is refused with `EINVAL`, where Node would block or read it.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use deno_core::op2;
use deno_error::JsErrorBox;
use serde::Serialize;

use crate::error::CodedError;
use crate::loader;

/// The kind of a directory entry or a stat result.
#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    File,
    Directory,
    Symlink,
    Other,
}

impl From<std::fs::FileType> for Kind {
    fn from(file_type: std::fs::FileType) -> Self {
        if file_type.is_symlink() {
            Self::Symlink
        } else if file_type.is_dir() {
            Self::Directory
        } else if file_type.is_file() {
            Self::File
        } else {
            Self::Other
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct Entry {
    name: String,
    kind: Kind,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Stat {
    kind: Kind,
    size: u64,
    mtime_ms: f64,
}

/// The file's bytes.
#[op2]
#[buffer]
pub(crate) fn op_engine_fs_read(#[string] path: &str) -> Result<Vec<u8>, JsErrorBox> {
    let path = absolute(path)?;
    read_regular(&path).map_err(|error| failure(&error, "open", &path))
}

/// The file as UTF-8 text, invalid sequences as U+FFFD.
#[op2]
#[string]
pub(crate) fn op_engine_fs_read_text(#[string] path: &str) -> Result<String, JsErrorBox> {
    let path = absolute(path)?;
    let limit = deno_core::v8::String::MAX_LENGTH;
    let (file, length) = open_regular(&path).map_err(|error| failure(&error, "open", &path))?;
    loader::check_size(&path, length, limit).map_err(JsErrorBox::from_err)?;
    let bytes = read_all(file).map_err(|error| failure(&error, "open", &path))?;
    loader::check_size(&path, bytes.len(), limit).map_err(JsErrorBox::from_err)?;
    Ok(loader::lossy_utf8(bytes))
}

/// A regular file's bytes, refused as [`open_regular`] refuses.
pub(crate) fn read_regular(path: &Path) -> io::Result<Vec<u8>> {
    open_regular(path).and_then(|(file, _)| read_all(file))
}

pub(crate) fn read_all(mut file: File) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// A regular file opened for reading, and its length, for any reader of a path user code
/// chose. Opening a FIFO or a device can block where an interrupt cannot reach, so
/// anything else is refused: a directory as `IsADirectory`, the rest as
/// [`NotRegularFile`]. The path is checked before the open, so a device the path names
/// is never opened. On Unix the opened handle is checked too, so a FIFO or a device
/// swapped in after the path check is opened without blocking, then refused; elsewhere
/// the check is by path only.
pub(crate) fn open_regular(path: &Path) -> io::Result<(File, usize)> {
    regular_len(&std::fs::metadata(path)?)?;
    open_checked(path)
}

fn open_checked(path: &Path) -> io::Result<(File, usize)> {
    let file = open_without_blocking(path)?;
    let length = regular_len(&file.metadata()?)?;
    Ok((file, length))
}

/// `O_NONBLOCK` makes opening a FIFO return at once; reads of a regular file ignore it.
/// `O_NOCTTY` keeps a terminal from becoming the process's controlling one.
#[cfg(unix)]
#[expect(
    clippy::disallowed_methods,
    reason = "read-only: the one open that needs flags File::open cannot set"
)]
fn open_without_blocking(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
}

#[cfg(not(unix))]
fn open_without_blocking(path: &Path) -> io::Result<File> {
    File::open(path)
}

fn regular_len(metadata: &Metadata) -> io::Result<usize> {
    if metadata.is_dir() {
        Err(io::ErrorKind::IsADirectory.into())
    } else if metadata.is_file() {
        Ok(usize::try_from(metadata.len()).unwrap_or(usize::MAX))
    } else {
        Err(io::Error::other(NotRegularFile))
    }
}

/// A FIFO, a socket or a device where the engine reads only regular files.
#[derive(Debug, thiserror::Error)]
#[error("not a regular file")]
pub(crate) struct NotRegularFile;

/// Whether anything exists at the path, following symlinks.
#[op2(fast)]
pub(crate) fn op_engine_fs_exists(#[string] path: &str) -> bool {
    absolute(path).is_ok_and(|path| path.exists())
}

/// The directory's entries, sorted by name.
#[op2]
#[serde]
pub(crate) fn op_engine_fs_readdir(#[string] path: &str) -> Result<Vec<Entry>, JsErrorBox> {
    let path = absolute(path)?;
    let mut entries = std::fs::read_dir(&path)
        .and_then(|entries| {
            entries
                .map(|entry| {
                    let entry = entry?;
                    Ok(Entry {
                        name: entry.file_name().to_string_lossy().into_owned(),
                        kind: entry.file_type()?.into(),
                    })
                })
                .collect::<io::Result<Vec<_>>>()
        })
        .map_err(|error| failure(&error, "scandir", &path))?;
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

/// `stat` when `follow`, else `lstat`.
#[op2]
#[serde]
pub(crate) fn op_engine_fs_stat(#[string] path: &str, follow: bool) -> Result<Stat, JsErrorBox> {
    let path = absolute(path)?;
    let (metadata, syscall) = if follow {
        (std::fs::metadata(&path), "stat")
    } else {
        (std::fs::symlink_metadata(&path), "lstat")
    };
    let metadata = metadata.map_err(|error| failure(&error, syscall, &path))?;
    let mtime_ms = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |since| since.as_secs_f64() * 1000.0);
    Ok(Stat {
        kind: metadata.file_type().into(),
        size: metadata.len(),
        mtime_ms,
    })
}

/// The canonical path.
#[op2]
#[string]
pub(crate) fn op_engine_fs_realpath(#[string] path: &str) -> Result<String, JsErrorBox> {
    let path = absolute(path)?;
    std::fs::canonicalize(&path)
        .map(|real| real.to_string_lossy().into_owned())
        .map_err(|error| failure(&error, "realpath", &path))
}

fn absolute(path: &str) -> Result<PathBuf, JsErrorBox> {
    let path = PathBuf::from(path);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(JsErrorBox::from_err(CodedError::new(
            "TypeError",
            "ERR_INVALID_ARG_VALUE",
            format!(
                "compact-engine: a file op needs an absolute path, got '{}'",
                path.display()
            ),
        )))
    }
}

/// Node's errno code and text for an I/O failure, in Node's message format.
fn failure(error: &io::Error, syscall: &str, path: &Path) -> JsErrorBox {
    let not_regular = error
        .get_ref()
        .is_some_and(<dyn std::error::Error + Send + Sync>::is::<NotRegularFile>);
    let (code, text) = match error.kind() {
        _ if not_regular => ("EINVAL", "compact-engine reads regular files only"),
        io::ErrorKind::NotFound => ("ENOENT", "no such file or directory"),
        io::ErrorKind::PermissionDenied => ("EACCES", "permission denied"),
        io::ErrorKind::IsADirectory => ("EISDIR", "illegal operation on a directory"),
        io::ErrorKind::NotADirectory => ("ENOTDIR", "not a directory"),
        _ => ("EIO", "i/o error"),
    };
    JsErrorBox::from_err(CodedError::new(
        "Error",
        code,
        format!("{code}: {text}, {syscall} '{}'", path.display()),
    ))
}

#[cfg(test)]
mod tests {
    use deno_error::JsErrorClass;

    use super::*;

    #[test]
    fn the_file_ops_refuse_a_relative_path() {
        assert!(absolute("/etc").is_ok());
        for path in ["etc", "./etc", "../etc", ""] {
            let error = absolute(path).unwrap_err();
            assert_eq!(error.get_class(), "TypeError", "{path}");
        }
    }

    /// The open past the path check: a file swapped for a FIFO lands here.
    #[cfg(unix)]
    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "mkfifo makes the FIFO; the test writes nothing else"
    )]
    fn the_handle_check_refuses_a_fifo_without_blocking() {
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("fifo");
        let status = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(status.success());
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || sender.send(open_checked(&fifo).map(|(_, length)| length)));
        let error = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("opening a FIFO blocked")
            .unwrap_err();
        assert!(
            error
                .get_ref()
                .is_some_and(<dyn std::error::Error + Send + Sync>::is::<NotRegularFile>),
            "{error:?}"
        );
    }

    #[test]
    fn a_missing_file_is_enoent_with_the_syscall_and_path() {
        let path = Path::new("/nonexistent/compact-engine");
        let error = std::fs::read(path).unwrap_err();
        let error = failure(&error, "open", path);
        assert_eq!(
            error.get_message(),
            "ENOENT: no such file or directory, open '/nonexistent/compact-engine'"
        );
    }
}
