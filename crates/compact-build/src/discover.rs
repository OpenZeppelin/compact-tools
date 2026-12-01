//! Finding the `.compact` files to compile.

use std::fs;
use std::path::Path;

use compact_toolchain::glob::file_glob;

use crate::node_path;
use crate::ui::{Tone, Ui};

const EXTENSION: &str = ".compact";

/// A file to compile, relative to `src`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    File(String),
    /// A name that is not UTF-8, shown lossily. Its compile fails, as Node's lossy path
    /// named no file.
    NotUtf8(String),
}

impl Source {
    /// The path as printed.
    #[must_use]
    pub fn shown(&self) -> &str {
        match self {
            Self::File(file) | Self::NotUtf8(file) => file,
        }
    }
}

/// The files to compile under `search_dir`.
///
/// Sorted by name bytes per directory so runs repeat; a subdirectory's files sit at its
/// position. Symlinks are skipped. A file is kept when it matches some `only` glob (or
/// `only` is empty) and no `exclude` glob, matched on its lossy name. An unreadable
/// directory or entry, or a directory whose name is not UTF-8, is reported on stderr and
/// skipped; it never fails the run.
#[must_use]
pub fn discover(
    search_dir: &str,
    src: &str,
    exclude: &[String],
    only: &[String],
    cwd: &Path,
    ui: &mut Ui<'_>,
) -> Vec<Source> {
    let walk = Walk {
        src,
        exclude,
        only,
        cwd,
    };
    let mut found = Vec::new();
    walk.dir(search_dir, ui, &mut found);
    found
}

struct Walk<'a> {
    src: &'a str,
    exclude: &'a [String],
    only: &'a [String],
    cwd: &'a Path,
}

impl Walk<'_> {
    fn dir(&self, dir: &str, ui: &mut Ui<'_>, found: &mut Vec<Source>) {
        let listing = match fs::read_dir(node_path::fs_path(self.cwd, dir)) {
            Ok(listing) => listing,
            Err(error) => {
                ui.eprint(&format!("Failed to read dir: {dir} {error}"), Tone::Plain);
                return;
            }
        };
        let mut entries = Vec::new();
        for entry in listing {
            match entry {
                Ok(entry) => entries.push(entry),
                Err(error) => ui.eprint(&format!("Error accessing {dir}: {error}"), Tone::Plain),
            }
        }
        entries.sort_by_key(fs::DirEntry::file_name);

        for entry in entries {
            let raw_name = entry.file_name();
            let lossy = raw_name.to_string_lossy();
            let full = node_path::join(&[dir, &lossy]);
            let utf8 = raw_name.to_str().is_some();
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(error) => {
                    ui.eprint(&format!("Error accessing {full}: {error}"), Tone::Plain);
                    continue;
                }
            };
            if file_type.is_dir() && !utf8 {
                ui.eprint(
                    &format!("Error accessing {full}: the file name is not valid UTF-8"),
                    Tone::Plain,
                );
            } else if file_type.is_dir() {
                self.dir(&full, ui, found);
            } else if file_type.is_file() && full.ends_with(EXTENSION) && self.keeps(&full, &lossy)
            {
                let cwd = self.cwd.to_string_lossy();
                let file = node_path::relative(self.src, &full, &cwd);
                found.push(if utf8 {
                    Source::File(file)
                } else {
                    Source::NotUtf8(file)
                });
            }
        }
    }

    fn keeps(&self, full: &str, name: &str) -> bool {
        let matches = |globs: &[String]| globs.iter().any(|glob| file_glob(glob, full, name));
        (self.only.is_empty() || matches(self.only)) && !matches(self.exclude)
    }
}

#[cfg(test)]
mod tests {
    use super::{Source, discover};
    use crate::ui::Ui;
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    fn touch(root: &Path, relative: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("a parent")).expect("dirs");
        fs::write(path, "").expect("the file is written");
    }

    fn sources(
        root: &Path,
        search: &str,
        exclude: &[&str],
        only: &[&str],
    ) -> (Vec<Source>, String) {
        let exclude: Vec<String> = exclude.iter().map(|&glob| glob.to_owned()).collect();
        let only: Vec<String> = only.iter().map(|&glob| glob.to_owned()).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let files = {
            let mut ui = Ui::new(&mut out, &mut err, false, false);
            discover(search, "src", &exclude, &only, root, &mut ui)
        };
        (files, String::from_utf8(err).expect("UTF-8"))
    }

    fn found(root: &Path, search: &str, exclude: &[&str], only: &[&str]) -> (Vec<String>, String) {
        let (files, err) = sources(root, search, exclude, only);
        let shown = files.iter().map(|file| file.shown().to_owned()).collect();
        (shown, err)
    }

    #[test]
    fn files_come_in_name_byte_order_with_subdirectories_in_place() {
        let root = tempfile::tempdir().expect("a temporary directory");
        for file in [
            "b.compact",
            "a.compact",
            "a/z.compact",
            "_x.compact",
            "B.compact",
        ] {
            touch(root.path(), &format!("src/{file}"));
        }

        let (files, err) = found(root.path(), "src", &[], &[]);

        assert_eq!(
            files,
            [
                "B.compact",
                "_x.compact",
                "a/z.compact",
                "a.compact",
                "b.compact"
            ]
        );
        assert_eq!(err, "");
    }

    #[test]
    fn only_non_compact_regular_files_are_skipped_and_symlinks_are_not_followed() {
        let root = tempfile::tempdir().expect("a temporary directory");
        touch(root.path(), "src/A.compact");
        touch(root.path(), "src/notes.txt");
        touch(root.path(), "outside/B.compact");
        std::os::unix::fs::symlink(root.path().join("outside"), root.path().join("src/linked"))
            .expect("a link");
        std::os::unix::fs::symlink(
            root.path().join("outside/B.compact"),
            root.path().join("src/L.compact"),
        )
        .expect("a link");

        assert_eq!(found(root.path(), "src", &[], &[]).0, ["A.compact"]);
    }

    #[test]
    fn paths_stay_relative_to_src_under_a_search_dir() {
        let root = tempfile::tempdir().expect("a temporary directory");
        touch(root.path(), "src/token/T.compact");

        assert_eq!(
            found(root.path(), "src/token", &[], &[]).0,
            ["token/T.compact"]
        );
    }

    #[test]
    fn only_applies_before_exclude() {
        let root = tempfile::tempdir().expect("a temporary directory");
        for file in ["MockA.compact", "MockB.compact", "C.compact"] {
            touch(root.path(), &format!("src/{file}"));
        }

        assert_eq!(
            found(root.path(), "src", &["*B*"], &["Mock*"]).0,
            ["MockA.compact"]
        );
    }

    #[test]
    fn an_archive_glob_does_not_match_an_archive_dir_at_the_src_root() {
        let root = tempfile::tempdir().expect("a temporary directory");
        touch(root.path(), "src/archive/Old.compact");

        assert_eq!(
            found(root.path(), "src", &["*/archive/*"], &[]).0,
            Vec::<String>::new()
        );
        assert_eq!(
            found(root.path(), "src/archive", &["archive/*"], &[]).0,
            ["archive/Old.compact"]
        );
    }

    #[test]
    fn a_missing_search_dir_is_reported_and_finds_nothing() {
        let root = tempfile::tempdir().expect("a temporary directory");

        let (files, err) = found(root.path(), "src", &[], &[]);

        assert!(files.is_empty());
        assert!(err.starts_with("Failed to read dir: src "), "{err}");
    }

    #[test]
    fn an_unreadable_subdirectory_is_reported_and_skipped() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().expect("a temporary directory");
        touch(root.path(), "src/A.compact");
        touch(root.path(), "src/locked/B.compact");
        let locked = root.path().join("src/locked");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");
        let readable = fs::read_dir(&locked).is_ok();

        let (files, err) = found(root.path(), "src", &[], &[]);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("chmod back");

        // Root reads every directory, so the run proves nothing there.
        if !readable {
            assert_eq!(files, ["A.compact"]);
            assert!(err.starts_with("Failed to read dir: src/locked "), "{err}");
        }
    }

    #[test]
    fn a_non_utf8_file_is_kept_by_its_lossy_name_and_a_non_utf8_dir_is_reported() {
        let root = tempfile::tempdir().expect("a temporary directory");
        touch(root.path(), "src/A.compact");
        let src = root.path().join("src");
        fs::write(src.join(OsStr::from_bytes(b"\xff.compact")), "").expect("written");
        fs::write(src.join(OsStr::from_bytes(b"X\xff.compact")), "").expect("written");
        fs::create_dir(src.join(OsStr::from_bytes(b"d\xff"))).expect("a directory");

        let (files, err) = sources(root.path(), "src", &["X*"], &[]);

        assert_eq!(
            files,
            [
                Source::File("A.compact".to_owned()),
                Source::NotUtf8("\u{fffd}.compact".to_owned()),
            ]
        );
        assert_eq!(
            err,
            "Error accessing src/d\u{fffd}: the file name is not valid UTF-8\n"
        );
    }
}
