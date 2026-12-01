//! The `compact-builder` steps after the compile: native filesystem work under
//! `<cwd>/dist`, and `tsc` as a subprocess.
//!
//! Every copy destination is lexically inside dist: an absolute rel is re-rooted under it,
//! a `..` rel is refused. No walk follows a symlink, the walk root included. Copies follow
//! a symlink at `dist` or at a destination, as `cp` does, but never a dangling one. Only
//! the artifact copy deletes through a `dist` symlink: as `cp -Rf` does, it removes a
//! destination file it cannot open, or an entry it replaces with a symlink.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use thiserror::Error;
use walkdir::WalkDir;

use crate::error::{EXIT_ERROR, EXIT_FAILED, ToExitCode};
use crate::fnmatch::fnmatch;
use crate::node_path;

/// The fixed output directory, relative to `cwd`; `--out` never changes it.
pub const DIST: &str = "dist";

const TSC: &str = "tsc";

const TSC_ARGS: [&str; 2] = ["--project", "tsconfig.build.json"];

/// Why a builder step failed. Only a failed `tsc` exits 1.
#[derive(Debug, Error)]
pub enum StepError {
    #[error("cannot clean dist")]
    Clean {
        #[source]
        source: io::Error,
    },
    #[error("cannot run tsc")]
    TscSpawn {
        #[source]
        source: io::Error,
    },
    /// `code` is `None` when a signal ended `tsc`.
    #[error("Command failed: tsc --project tsconfig.build.json\n{stderr}")]
    TscFailed {
        code: Option<i32>,
        stdout: String,
        stderr: String,
    },
    #[error("cannot read dist")]
    ReadDist {
        #[source]
        source: io::Error,
    },
    #[error("cannot remove {}", path.display())]
    RemoveWitnesses {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// `skipped` holds the step's skip lines, this copy's included.
    #[error("cannot copy {} to {}", from.display(), to.display())]
    CopyCompact {
        from: PathBuf,
        to: PathBuf,
        #[source]
        source: io::Error,
        skipped: String,
    },
    /// A hierarchical copy whose destination would leave dist.
    #[error("refusing to copy outside dist: {path}")]
    Escape { path: String },
}

impl ToExitCode for StepError {
    fn exit_code(&self) -> u8 {
        match self {
            Self::TscFailed { .. } => EXIT_FAILED,
            Self::Clean { .. }
            | Self::TscSpawn { .. }
            | Self::ReadDist { .. }
            | Self::RemoveWitnesses { .. }
            | Self::CopyCompact { .. }
            | Self::Escape { .. } => EXIT_ERROR,
        }
    }
}

/// What a step printed: `tsc` output, or a copy step's skip lines in `stderr`, where TS
/// showed the shell tools' diagnostics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StepOutput {
    pub stdout: String,
    pub stderr: String,
}

/// Which `.compact` files the dist copy takes, matched as `find` matches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CopyFilters {
    /// OR-ed; empty takes every file.
    pub includes: Vec<String>,
    pub excludes: Vec<String>,
}

impl CopyFilters {
    /// A glob holding `/` matches `find_text`, the path as `find <src>` prints it; any other
    /// glob matches the file name.
    #[must_use]
    pub fn selects(&self, find_text: &str, name: &str) -> bool {
        let hit = |glob: &String| fnmatch(glob, if glob.contains('/') { find_text } else { name });
        (self.includes.is_empty() || self.includes.iter().any(hit))
            && !self.excludes.iter().any(hit)
    }
}

/// Removes `<cwd>/dist` itself, never a symlink's target, and ignores `--out`. Then
/// creates it empty.
/// # Errors
/// [`StepError::Clean`].
pub fn clean_dist(cwd: &Path) -> Result<StepOutput, StepError> {
    let dist = cwd.join(DIST);
    let removed = match fs::symlink_metadata(&dist) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(&dist),
        Ok(_) => fs::remove_file(&dist),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    };
    removed
        .and_then(|()| fs::create_dir_all(&dist))
        .map_err(|source| StepError::Clean { source })?;
    Ok(StepOutput::default())
}

/// `tsc --project tsconfig.build.json` from PATH, in `cwd`, output captured. A
/// signal-killed child fails: test `status.success()`, never `code().unwrap_or(0)`.
/// # Errors
/// [`StepError::TscSpawn`] when it cannot start, [`StepError::TscFailed`] when it fails.
pub fn compile_typescript(cwd: &Path) -> Result<StepOutput, StepError> {
    run_tsc(OsStr::new(TSC), cwd)
}

fn run_tsc(program: &OsStr, cwd: &Path) -> Result<StepOutput, StepError> {
    let output = Command::new(program)
        .args(TSC_ARGS)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .output()
        .map_err(|source| StepError::TscSpawn { source })?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if output.status.success() {
        Ok(StepOutput { stdout, stderr })
    } else {
        Err(StepError::TscFailed {
            code: output.status.code(),
            stdout,
            stderr,
        })
    }
}

/// Copies every top-level entry of `<src>/artifacts` not starting with `.` into
/// `dist/artifacts`, and never fails.
///
/// Recreates symlinks and skips special files. A source directory that is
/// `dist/artifacts` itself is skipped, as `cp -R` refuses to copy a directory into itself.
/// Says why only when `dist/artifacts` cannot be created; TS hid `cp`'s errors.
#[must_use]
pub fn copy_artifacts(cwd: &Path, src: &str) -> StepOutput {
    let source = cwd.join(src).join("artifacts");
    // An empty src names no directory, so nothing is read from the cwd.
    let entries = if src.is_empty() {
        Vec::new()
    } else {
        listing(&source).unwrap_or_default()
    };
    let destination = cwd.join(DIST).join("artifacts");
    let output = skip_all_unless_dir(cwd, &Path::new(DIST).join("artifacts"), "artifact");
    let destination_id = fs::metadata(&destination)
        .ok()
        .map(|metadata| (metadata.dev(), metadata.ino()));
    for name in entries {
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let _ = copy_tree(
            &source.join(&name),
            &destination.join(&name),
            destination_id,
        );
    }
    output
}

/// Removes every real directory named `witnesses` below `<cwd>/dist`. Follows no symlink,
/// `dist` itself included, so nothing outside dist is removed.
/// # Errors
/// [`StepError::ReadDist`] when the walk fails, else the first
/// [`StepError::RemoveWitnesses`]; every removal is attempted.
pub fn remove_witnesses(cwd: &Path) -> Result<StepOutput, StepError> {
    let mut first_error = None;
    let mut walk = walk(&cwd.join(DIST)).into_iter();
    while let Some(entry) = walk.next() {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                first_error.get_or_insert(StepError::ReadDist {
                    source: io::Error::from(error),
                });
                continue;
            }
        };
        if entry.depth() > 0 && entry.file_type().is_dir() && entry.file_name() == "witnesses" {
            if let Err(source) = fs::remove_dir_all(entry.path()) {
                first_error.get_or_insert(StepError::RemoveWitnesses {
                    path: entry.path().to_owned(),
                    source,
                });
            }
            walk.skip_current_dir();
        }
    }
    first_error.map_or(Ok(StepOutput::default()), Err)
}

/// Copies each selected `.compact` file to `dist/<file name>`, ignoring every error.
/// Sorted walk: the last same-named file in name order wins. Says why only when `dist`
/// cannot be created; TS hid `cp`'s errors.
#[must_use]
pub fn copy_compact_flat(cwd: &Path, src: &str, filters: &CopyFilters) -> StepOutput {
    let dist = cwd.join(DIST);
    let output = skip_all_unless_dir(cwd, Path::new(DIST), ".compact file");
    for file in select_compact(cwd, src, filters) {
        let _ = copy_file(&file.path, &dist.join(&file.name), false);
    }
    output
}

/// Copies each selected `.compact` file to `dist/<rel>`, `rel` being its `find` text minus
/// a literal `<src>/` prefix. Attempts every file; only the last one's failure fails the
/// step. Each failed copy adds a skip line, as `cp` printed one.
/// # Errors
/// [`StepError::Escape`] before any copy when a `rel` holds `..`; else
/// [`StepError::CopyCompact`] when the last copy fails.
pub fn copy_compact_hierarchical(
    cwd: &Path,
    src: &str,
    filters: &CopyFilters,
) -> Result<StepOutput, StepError> {
    let prefix = format!("{src}/");
    let selected: Vec<(SelectedFile, PathBuf)> = select_compact(cwd, src, filters)
        .into_iter()
        .map(|file| {
            let text = file.find_text.as_bytes();
            let mut rel = text.strip_prefix(prefix.as_bytes()).unwrap_or(text);
            while let Some(rest) = rel.strip_prefix(b"/") {
                rel = rest;
            }
            let rel = PathBuf::from(OsStr::from_bytes(rel));
            (file, rel)
        })
        .collect();
    if let Some((_, rel)) = selected
        .iter()
        .find(|(_, rel)| rel.components().any(|part| part == Component::ParentDir))
    {
        return Err(StepError::Escape {
            path: rel.to_string_lossy().into_owned(),
        });
    }
    let dist = cwd.join(DIST);
    let mut skipped = Vec::new();
    let mut last = Ok(());
    for (file, rel) in &selected {
        let to = dist.join(rel);
        let shown = Path::new(DIST).join(rel);
        let parent = shown.parent().unwrap_or(Path::new(DIST));
        last = match fs::create_dir_all(cwd.join(parent)) {
            Err(error) => {
                skipped.push(format!(
                    "skipped {}: {}",
                    shown.display(),
                    why_not_dir(cwd, parent, &error)
                ));
                Err(error)
            }
            Ok(()) => copy_file(&file.path, &to, false).inspect_err(|error| {
                skipped.push(format!("skipped {}: {error}", shown.display()));
            }),
        }
        .map_err(|source| (file.path.clone(), to, source));
    }
    let skipped = skipped.join("\n");
    match last {
        Ok(()) => Ok(StepOutput {
            stdout: String::new(),
            stderr: skipped,
        }),
        Err((from, to, source)) => Err(StepError::CopyCompact {
            from,
            to,
            source,
            skipped,
        }),
    }
}

/// Copies each regular file among `paths` (symlinks followed) to `dist/<file name>`.
/// Missing paths, directories and paths with no file name are skipped; never fails. Says
/// why only when `dist` cannot be created; TS hid `cp`'s errors.
#[must_use]
pub fn copy_extra(cwd: &Path, paths: &[String]) -> StepOutput {
    let dist = cwd.join(DIST);
    let output = skip_all_unless_dir(cwd, Path::new(DIST), "--copy file");
    for path in paths {
        if let Some(name) = Path::new(path).file_name() {
            let _ = copy_file(&cwd.join(path), &dist.join(name), false);
        }
    }
    output
}

/// Creates `<cwd>/<dir>`; when that fails, one line saying every `what` is skipped and why.
fn skip_all_unless_dir(cwd: &Path, dir: &Path, what: &str) -> StepOutput {
    let stderr = match fs::create_dir_all(cwd.join(dir)) {
        Ok(()) => String::new(),
        Err(error) => format!("skipped every {what}: {}", why_not_dir(cwd, dir, &error)),
    };
    StepOutput {
        stdout: String::new(),
        stderr,
    }
}

/// Why `<cwd>/<dir>` could not be created: its first part that is a dangling symlink or
/// not a directory, else `error`.
fn why_not_dir(cwd: &Path, dir: &Path, error: &io::Error) -> String {
    let mut part = PathBuf::new();
    for component in dir.components() {
        part.push(component);
        let path = cwd.join(&part);
        let Ok(entry) = fs::symlink_metadata(&path) else {
            break;
        };
        match fs::metadata(&path) {
            Err(found) if entry.is_symlink() && found.kind() == io::ErrorKind::NotFound => {
                return format!("{} is a dangling symlink", part.display());
            }
            Ok(target) if !target.is_dir() => {
                return format!("{} is not a directory", part.display());
            }
            _ => {}
        }
    }
    error.to_string()
}

/// A `.compact` file the dist copy selected. Names are bytes, as `find` and `cp` saw them.
struct SelectedFile {
    path: PathBuf,
    name: OsString,
    /// The path as `find <src>` prints it, `<src>` as typed.
    find_text: OsString,
}

/// Regular `*.compact` files under `<src>`, sorted pre-order, that pass `filters`. The
/// globs match the lossy text of a name that is not UTF-8. Walk errors are skipped, as
/// `find` reports them and goes on.
fn select_compact(cwd: &Path, src: &str, filters: &CopyFilters) -> Vec<SelectedFile> {
    let root = node_path::fs_path(cwd, src);
    let separator: &[u8] = if src.ends_with('/') { b"" } else { b"/" };
    walk(&root)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| {
            let name = entry.file_name().to_owned();
            if !name.as_bytes().ends_with(b".compact") {
                return None;
            }
            let rel = entry
                .path()
                .strip_prefix(&root)
                .ok()?
                .components()
                .map(|part| part.as_os_str().as_bytes())
                .collect::<Vec<_>>()
                .join(&b'/');
            // A `--src` that is itself a file is the walk's only entry; find prints it bare.
            let mut find_text = src.as_bytes().to_vec();
            if !rel.is_empty() {
                find_text.extend_from_slice(separator);
                find_text.extend_from_slice(&rel);
            }
            let find_text = OsString::from_vec(find_text);
            filters
                .selects(&find_text.to_string_lossy(), &name.to_string_lossy())
                .then(|| SelectedFile {
                    path: entry.into_path(),
                    name,
                    find_text,
                })
        })
        .collect()
}

/// A sorted walk that follows no symlink, the root included.
fn walk(root: &Path) -> WalkDir {
    WalkDir::new(root)
        .follow_links(false)
        .follow_root_links(false)
        .sort_by_file_name()
}

/// The names in `directory`, sorted, read in full before anything is written.
fn listing(directory: &Path) -> io::Result<Vec<OsString>> {
    let mut names = fs::read_dir(directory)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<io::Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

/// `cp -Rf` of one entry: directories recurse, symlinks are recreated from their text,
/// regular files are copied, special files are skipped. The directory whose `(dev, ino)`
/// is `skip`, the destination root, is never entered.
fn copy_tree(from: &Path, to: &Path, skip: Option<(u64, u64)>) -> io::Result<()> {
    let metadata = fs::symlink_metadata(from)?;
    if metadata.is_symlink() {
        let target = fs::read_link(from)?;
        if fs::symlink_metadata(to).is_ok_and(|existing| !existing.is_dir()) {
            fs::remove_file(to)?;
        }
        return std::os::unix::fs::symlink(target, to);
    }
    if metadata.is_dir() {
        if skip == Some((metadata.dev(), metadata.ino())) {
            return Ok(());
        }
        let names = listing(from)?;
        fs::create_dir_all(to)?;
        for name in names {
            let _ = copy_tree(&from.join(&name), &to.join(&name), skip);
        }
        return Ok(());
    }
    if metadata.is_file() {
        return copy_file(from, to, true);
    }
    Ok(())
}

/// Copies a regular file, following symlinks on both sides as `cp` does. Refuses a
/// dangling destination link, as `cp` does; a FIFO or device destination, which would
/// block or write to a device; and a destination that is the source itself, which
/// `fs::copy` would truncate. `force` is `cp -f`: a destination that cannot be opened for
/// writing is removed first.
fn copy_file(from: &Path, to: &Path, force: bool) -> io::Result<()> {
    let source = fs::metadata(from)?;
    if !source.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    if fs::symlink_metadata(to).is_ok_and(|entry| entry.is_symlink())
        && fs::metadata(to).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    {
        return Err(io::Error::other("the destination is a dangling symlink"));
    }
    if let Ok(existing) = fs::metadata(to) {
        if !existing.is_file() && !existing.is_dir() {
            return Err(io::Error::other("the destination is a FIFO or device"));
        }
        if (existing.dev(), existing.ino()) == (source.dev(), source.ino()) {
            return Err(io::Error::other("the destination is the source itself"));
        }
        if force && existing.is_file() && fs::OpenOptions::new().write(true).open(to).is_err() {
            // A source that cannot be read leaves the destination in place, as `cp -f` does.
            fs::File::open(from)?;
            fs::remove_file(to)?;
        }
    }
    fs::copy(from, to).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::{
        CopyFilters, StepError, clean_dist, copy_artifacts, copy_compact_flat,
        copy_compact_hierarchical, copy_extra, remove_witnesses, run_tsc,
    };
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::Path;

    #[test]
    fn tsc_runs_in_the_given_cwd_not_the_process_cwd() {
        let root = tempfile::tempdir().expect("a temporary directory");
        let tsc = root.path().join("tsc");
        fs::write(&tsc, "#!/bin/sh\npwd\n").expect("the stub is written");
        fs::set_permissions(&tsc, fs::Permissions::from_mode(0o755)).expect("chmod");
        let cwd = root.path().join("project");
        fs::create_dir(&cwd).expect("dirs");

        let output = run_tsc(tsc.as_os_str(), &cwd).expect("the stub runs");

        let shown = cwd.canonicalize().expect("the cwd exists");
        assert_eq!(output.stdout, format!("{}\n", shown.display()));
    }

    fn write(root: &Path, relative: &str, contents: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("a parent")).expect("dirs");
        fs::write(path, contents).expect("the file is written");
    }

    fn read(root: &Path, relative: &str) -> String {
        fs::read_to_string(root.join(relative)).expect("the file is readable")
    }

    #[test]
    fn clean_dist_unlinks_a_dist_symlink_and_keeps_its_target() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "outside/keep.txt", "keep");
        symlink(root.path().join("outside"), root.path().join("dist")).expect("a link");

        clean_dist(root.path()).expect("the clean succeeds");

        assert!(
            fs::symlink_metadata(root.path().join("dist"))
                .expect("dist")
                .is_dir()
        );
        assert_eq!(read(root.path(), "outside/keep.txt"), "keep");
    }

    #[test]
    fn clean_dist_keeps_the_targets_of_symlinks_inside_dist() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "outside/keep.txt", "keep");
        write(root.path(), "dist/old.txt", "old");
        symlink(root.path().join("outside"), root.path().join("dist/link")).expect("a link");

        clean_dist(root.path()).expect("the clean succeeds");

        assert_eq!(
            fs::read_dir(root.path().join("dist"))
                .expect("dist")
                .count(),
            0
        );
        assert_eq!(read(root.path(), "outside/keep.txt"), "keep");
    }

    #[test]
    fn clean_dist_removes_a_regular_file_named_dist() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "dist", "a file");

        clean_dist(root.path()).expect("the clean succeeds");

        assert!(root.path().join("dist").is_dir());
    }

    #[test]
    fn witness_removal_follows_no_symlink() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "dist/a/witnesses/W.js", "");
        write(root.path(), "outside/w/keep.js", "");
        write(root.path(), "outside/tree/witnesses/keep.js", "");
        fs::create_dir_all(root.path().join("dist/b")).expect("dirs");
        symlink(
            root.path().join("outside/w"),
            root.path().join("dist/b/witnesses"),
        )
        .expect("link");
        symlink(root.path().join("outside/tree"), root.path().join("dist/c")).expect("link");

        remove_witnesses(root.path()).expect("the removal succeeds");

        assert!(!root.path().join("dist/a/witnesses").exists());
        assert!(root.path().join("dist/a").is_dir());
        assert!(fs::symlink_metadata(root.path().join("dist/b/witnesses")).is_ok());
        assert!(root.path().join("outside/w/keep.js").is_file());
        assert!(root.path().join("outside/tree/witnesses/keep.js").is_file());
    }

    #[test]
    fn a_dist_symlink_is_not_descended_for_witness_removal() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "real_dist/witnesses/W.js", "");
        symlink(root.path().join("real_dist"), root.path().join("dist")).expect("a link");

        remove_witnesses(root.path()).expect("the removal succeeds");

        assert!(root.path().join("real_dist/witnesses/W.js").is_file());
    }

    #[test]
    fn a_missing_dist_fails_witness_removal() {
        let root = tempfile::tempdir().expect("a temporary directory");

        let error = remove_witnesses(root.path()).expect_err("dist is missing");

        assert!(matches!(error, StepError::ReadDist { .. }), "{error}");
    }

    #[test]
    fn copy_of_a_file_already_in_dist_keeps_its_bytes() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "dist/package.json", "{}\n");

        let _ = copy_extra(root.path(), &["dist/package.json".to_owned()]);

        assert_eq!(read(root.path(), "dist/package.json"), "{}\n");
    }

    #[test]
    fn a_src_of_dist_never_truncates_its_files() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "dist/A.compact", "a");
        write(root.path(), "dist/artifacts/X/i.js", "x");

        let _ = copy_compact_flat(root.path(), "dist", &CopyFilters::default());
        let _ = copy_artifacts(root.path(), "dist");

        assert_eq!(read(root.path(), "dist/A.compact"), "a");
        assert_eq!(read(root.path(), "dist/artifacts/X/i.js"), "x");
    }

    #[test]
    fn copy_extra_skips_paths_without_a_file_name_and_keeps_the_last_basename() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "a/x.txt", "a");
        write(root.path(), "b/x.txt", "b");
        fs::create_dir_all(root.path().join("dir")).expect("dirs");

        let paths = ["a/x.txt", "b/x.txt", "..", "/", "a/..", "dir", "missing"];
        let _ = copy_extra(root.path(), &paths.map(str::to_owned));

        assert_eq!(read(root.path(), "dist/x.txt"), "b");
        assert_eq!(
            fs::read_dir(root.path().join("dist"))
                .expect("dist")
                .count(),
            1
        );
    }

    #[test]
    fn copying_artifacts_recreates_symlinks_and_skips_a_fifo() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "src/artifacts/A/index.js", "a");
        write(root.path(), "src/artifacts/.hidden", "");
        write(root.path(), "src/artifacts/A/.nested", "n");
        write(root.path(), "outside/keep.txt", "keep");
        symlink(
            root.path().join("outside"),
            root.path().join("src/artifacts/link"),
        )
        .expect("link");
        let fifo = root.path().join("src/artifacts/pipe");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("mkfifo runs");
        assert!(made.success());

        let _ = copy_artifacts(root.path(), "src");

        let out = root.path().join("dist/artifacts");
        assert_eq!(read(&out, "A/index.js"), "a");
        assert_eq!(read(&out, "A/.nested"), "n");
        assert!(!out.join(".hidden").exists());
        assert_eq!(
            fs::read_link(out.join("link")).expect("a link"),
            root.path().join("outside")
        );
        assert!(fs::symlink_metadata(out.join("pipe")).is_err());
        assert_eq!(read(root.path(), "outside/keep.txt"), "keep");
    }

    #[test]
    fn copying_artifacts_terminates_when_dist_points_into_src_artifacts() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "src/artifacts/A/index.js", "a");
        symlink(root.path().join("src/artifacts"), root.path().join("dist")).expect("a link");

        let _ = copy_artifacts(root.path(), "src");

        assert_eq!(read(root.path(), "src/artifacts/artifacts/A/index.js"), "a");
        assert!(
            !root
                .path()
                .join("src/artifacts/artifacts/artifacts")
                .exists()
        );
    }

    #[test]
    fn a_dotdot_rel_is_refused_before_any_copy() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "contracts/src/A.compact", "a");
        let cwd = root.path().join("contracts");

        let error = copy_compact_hierarchical(&cwd, "../contracts/src/", &CopyFilters::default())
            .expect_err("the destination leaves dist");

        assert_eq!(
            error.to_string(),
            "refusing to copy outside dist: ../contracts/src/A.compact"
        );
        assert!(!cwd.join("dist").exists());
        assert_eq!(read(&cwd, "src/A.compact"), "a");
    }

    #[test]
    fn an_absolute_src_with_a_trailing_slash_copies_under_dist() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "src/a/A.compact", "a");
        let src = format!("{}/src/", root.path().display());

        copy_compact_hierarchical(root.path(), &src, &CopyFilters::default())
            .expect("the copy succeeds");

        let rel = format!("{}/src/a/A.compact", root.path().display());
        assert_eq!(
            read(&root.path().join("dist"), rel.trim_start_matches('/')),
            "a"
        );
        assert_eq!(read(root.path(), "src/a/A.compact"), "a");
    }

    #[test]
    fn hierarchical_copy_fails_only_when_the_last_selected_copy_fails() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "src/m/X.compact", "x");
        write(root.path(), "src/n/Y.compact", "y");
        let filters = CopyFilters::default();

        write(root.path(), "dist/m", "a file");
        copy_compact_hierarchical(root.path(), "src", &filters).expect("only m failed");
        assert_eq!(read(root.path(), "dist/n/Y.compact"), "y");

        fs::remove_file(root.path().join("dist/m")).expect("removed");
        fs::remove_dir_all(root.path().join("dist/n")).expect("removed");
        write(root.path(), "dist/n", "a file");
        let error = copy_compact_hierarchical(root.path(), "src", &filters).expect_err("n failed");
        assert!(error.to_string().starts_with("cannot copy "), "{error}");
    }

    #[test]
    fn a_src_that_is_a_file_copies_to_its_own_path_under_dist() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "lib/A.compact", "a");

        copy_compact_hierarchical(root.path(), "lib/A.compact", &CopyFilters::default())
            .expect("the copy succeeds");

        assert_eq!(read(root.path(), "dist/lib/A.compact"), "a");
    }

    #[test]
    fn the_flat_copy_keeps_the_last_same_named_file_in_name_order() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "src/a/X.compact", "a");
        write(root.path(), "src/b/X.compact", "b");

        let _ = copy_compact_flat(root.path(), "src", &CopyFilters::default());

        assert_eq!(read(root.path(), "dist/X.compact"), "b");
    }

    #[test]
    fn copy_filters_match_find_text_for_slash_globs_and_names_otherwise() {
        let filters = CopyFilters {
            includes: Vec::new(),
            excludes: vec!["*/archive/*".to_owned(), "Mock*".to_owned()],
        };

        assert!(filters.selects("src/token/T.compact", "T.compact"));
        assert!(!filters.selects("src/archive/T.compact", "T.compact"));
        assert!(!filters.selects("src/MockT.compact", "MockT.compact"));
        let only = CopyFilters {
            includes: vec!["[AB].compact".to_owned()],
            excludes: Vec::new(),
        };
        assert!(only.selects("src/A.compact", "A.compact"));
        assert!(!only.selects("src/C.compact", "C.compact"));
    }

    #[test]
    fn each_step_resolves_dist_against_the_given_cwd() {
        let root = tempfile::tempdir().expect("a temporary directory");
        write(root.path(), "src/A.compact", "a");
        let filters = CopyFilters::default();

        clean_dist(root.path()).expect("clean");
        let _ = copy_artifacts(root.path(), "src");
        remove_witnesses(root.path()).expect("witnesses");
        let _ = copy_compact_flat(root.path(), "src", &filters);
        copy_compact_hierarchical(root.path(), "src", &filters).expect("hierarchical");
        let _ = copy_extra(root.path(), &["src/A.compact".to_owned()]);

        assert!(root.path().join("dist/A.compact").is_file());
        assert!(!Path::new(env!("CARGO_MANIFEST_DIR")).join("dist").exists());
    }
}
