//! The types set: the embedded sources as TypeScript files behind a checked `index.ts`,
//! for a project that type-checks specs importing the package with no package installed.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use crate::{Error, sources};

/// The line every written file carries: a file with it may be replaced or removed.
const MARK: &str = "// Written by compact-test. Do not edit.\n";

/// Keeps type errors inside the written sources (their Node and midnight-js imports) out
/// of the project's check.
const NO_CHECK: &str = "// @ts-nocheck\n";

/// Checked: a project without `@midnightntwrk/compact-runtime-v1` fails to resolve it
/// instead of reading every runtime type as `any`.
const INDEX: &str =
    "import type {} from '@midnightntwrk/compact-runtime-v1';\nexport * from './src/index.js';\n";

/// Writes the types set under `dir`: `index.ts`, and `src/<path>` for each of
/// [`sources`] with `// @ts-nocheck` and the written-by line above the source text.
/// A second run writes the same bytes.
///
/// `dir` must be absent, empty, or hold only files this function wrote. Those are
/// replaced, and the ones no longer in the set are removed with the directories they
/// leave empty. Any other file, a symlink, or a directory where a file of the set goes,
/// at or under `dir`, stops the write before anything changes.
///
/// A `..` after a directory name is refused: it would hide what the scan must see. A
/// leading `..` is left to the OS, which resolves it against the real directory.
///
/// # Errors
/// [`Error::Refused`] naming the offending path; [`Error::Write`] with the path the OS
/// failed on.
pub fn write_types(dir: &Path) -> Result<(), Error> {
    let dir = resolve_target(dir)?;
    if fs::symlink_metadata(&dir).is_ok_and(|metadata| metadata.is_file()) {
        return Err(refused(&dir, &dir, "is a file, not a directory"));
    }
    let mut written = Vec::new();
    collect_written(&dir, &dir, &mut written)?;
    let set = types_set(&dir);
    if let Some((path, _)) = set.iter().find(|(path, _)| path.is_dir()) {
        return Err(refused(
            &dir,
            path,
            "is a directory where a types file goes",
        ));
    }
    // Stale files go first: one may sit where the set needs a directory.
    let current: BTreeSet<&PathBuf> = set.iter().map(|(path, _)| path).collect();
    for stale in written.iter().filter(|path| !current.contains(path)) {
        fs::remove_file(stale).map_err(|source| write_error(stale, source))?;
        // `remove_dir` fails on a directory that is not empty, which ends the walk.
        let below = |at: &&Path| at.starts_with(&dir) && *at != dir;
        for parent in stale.ancestors().skip(1).take_while(below) {
            if fs::remove_dir(parent).is_err() {
                break;
            }
        }
    }
    for (path, text) in &set {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| write_error(parent, source))?;
        }
        fs::write(path, text).map_err(|source| write_error(path, source))?;
    }
    Ok(())
}

/// `dir` without `.` components or a trailing `/`, so `link/` and `link/.` name the
/// link itself. A `..` after a name is refused.
fn resolve_target(dir: &Path) -> Result<PathBuf, Error> {
    let mut named = false;
    for component in dir.components() {
        match component {
            Component::ParentDir if named => {
                return Err(refused(dir, dir, "holds \"..\" after a directory name"));
            }
            Component::Normal(_) => named = true,
            _ => {}
        }
    }
    Ok(dir.components().collect())
}

/// Each file of the set under `dir`, with its text.
fn types_set(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut set = vec![(dir.join("index.ts"), format!("{MARK}{INDEX}"))];
    for source in sources() {
        let path = source
            .path
            .split('/')
            .fold(dir.join("src"), |at, part| at.join(part));
        set.push((path, format!("{NO_CHECK}{MARK}{}", source.text)));
    }
    set
}

/// The files at or under `path`, inside the target `dir`, that carry the written-by
/// line. Anything else there is refused.
fn collect_written(dir: &Path, path: &Path, written: &mut Vec<PathBuf>) -> Result<(), Error> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(write_error(path, error)),
    };
    let kind = metadata.file_type();
    if kind.is_symlink() {
        Err(refused(dir, path, "is a symlink"))
    } else if kind.is_dir() {
        for entry in fs::read_dir(path).map_err(|source| write_error(path, source))? {
            let entry = entry.map_err(|source| write_error(path, source))?;
            collect_written(dir, &entry.path(), written)?;
        }
        Ok(())
    } else if kind.is_file() && carries_mark(path)? {
        written.push(path.to_owned());
        Ok(())
    } else {
        Err(refused(dir, path, "was not written by compact-test"))
    }
}

/// Whether the file at `path` starts with a header: only the header's length is read.
fn carries_mark(path: &Path) -> Result<bool, Error> {
    let header = format!("{NO_CHECK}{MARK}");
    let mut start = Vec::with_capacity(header.len());
    fs::File::open(path)
        .and_then(|file| {
            file.take(u64::try_from(header.len()).unwrap_or(u64::MAX))
                .read_to_end(&mut start)
        })
        .map_err(|source| write_error(path, source))?;
    Ok(start.starts_with(MARK.as_bytes()) || start.starts_with(header.as_bytes()))
}

fn refused(dir: &Path, path: &Path, reason: &'static str) -> Error {
    Error::Refused {
        dir: dir.to_owned(),
        path: path.to_owned(),
        reason,
    }
}

fn write_error(path: &Path, source: io::Error) -> Error {
    Error::Write {
        path: path.to_owned(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every file under `dir`, `/`-separated and relative to it, sorted.
    fn listing(dir: &Path) -> Vec<String> {
        let mut files = Vec::new();
        let mut pending = vec![dir.to_owned()];
        while let Some(at) = pending.pop() {
            for entry in fs::read_dir(&at).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    let relative = path.strip_prefix(dir).unwrap();
                    files.push(relative.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        files.sort();
        files
    }

    fn refused_path(dir: &Path) -> PathBuf {
        match write_types(dir).unwrap_err() {
            Error::Refused { path, .. } => path,
            other => panic!("not a refusal: {other:?}"),
        }
    }

    #[test]
    fn a_refusal_names_the_target_and_the_offending_path() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("types");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/mine.ts"), "export {};\n").unwrap();
        assert_eq!(
            write_types(&dir).unwrap_err().to_string(),
            format!(
                "cannot write types into {}: {} was not written by compact-test",
                dir.display(),
                dir.join("src/mine.ts").display()
            )
        );
    }

    #[test]
    fn a_marked_file_where_a_directory_goes_is_replaced() {
        let temp = tempfile::tempdir().unwrap();
        write_types(temp.path()).unwrap();
        let fresh = listing(temp.path());
        fs::remove_dir_all(temp.path().join("src/core")).unwrap();
        fs::write(
            temp.path().join("src/core"),
            "// Written by compact-test. Do not edit.\n",
        )
        .unwrap();
        write_types(temp.path()).unwrap();
        assert_eq!(listing(temp.path()), fresh);
    }

    #[test]
    fn a_directory_where_a_file_goes_is_refused_before_any_write() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("index.ts")).unwrap();
        assert_eq!(refused_path(temp.path()), temp.path().join("index.ts"));
        assert!(!temp.path().join("src").exists());
    }

    /// A project with an unmarked `index.ts` and an unmarked file at a set path.
    fn user_project(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let set_path = dir.join("src").join(sources()[0].path);
        fs::create_dir_all(set_path.parent().unwrap()).unwrap();
        fs::write(dir.join("index.ts"), "export const mine = 1;\n").unwrap();
        fs::write(&set_path, "export const mineSrc = 2;\n").unwrap();
        [dir.join("index.ts"), set_path]
            .into_iter()
            .map(|path| {
                let bytes = fs::read(&path).unwrap();
                (path, bytes)
            })
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn a_dot_dot_after_a_name_is_refused_before_anything_changes() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("project");
        let files = user_project(&project);
        for spelling in ["nope/..", "src/../nope/..", "nope/../src", "a/./nope/.."] {
            let target = project.join(spelling);
            match write_types(&target).unwrap_err() {
                Error::Refused { dir, reason, .. } => {
                    assert_eq!(dir, target, "{spelling}");
                    assert_eq!(reason, "holds \"..\" after a directory name");
                }
                other => panic!("{spelling}: not a refusal: {other:?}"),
            }
            assert!(!project.join("nope").exists(), "{spelling}");
            for (path, bytes) in &files {
                assert_eq!(&fs::read(path).unwrap(), bytes, "{spelling}");
            }
        }
        let user = temp.path().join("types");
        let user_files = user_project(&user);
        let types = project.join("types");
        std::os::unix::fs::symlink(&user, &types).unwrap();
        assert!(matches!(
            write_types(&types.join("src/..")),
            Err(Error::Refused { .. })
        ));
        for (path, bytes) in &user_files {
            assert_eq!(&fs::read(path).unwrap(), bytes);
        }
    }

    #[test]
    fn a_dot_segment_in_the_target_still_writes() {
        let temp = tempfile::tempdir().unwrap();
        write_types(&temp.path().join("a/./b")).unwrap();
        assert!(temp.path().join("a/b/index.ts").is_file());
    }

    #[test]
    fn a_marked_file_as_the_target_is_refused_and_its_parent_kept() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().join("parent");
        fs::create_dir(&parent).unwrap();
        let target = parent.join("types");
        fs::write(&target, "// Written by compact-test. Do not edit.\n").unwrap();
        let before = fs::metadata(&parent).unwrap().modified().unwrap();
        assert_eq!(refused_path(&target), target);
        assert!(target.is_file());
        assert_eq!(fs::metadata(&parent).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn a_directory_emptied_of_stale_files_is_removed() {
        let temp = tempfile::tempdir().unwrap();
        write_types(temp.path()).unwrap();
        fs::create_dir_all(temp.path().join("src/old/deeper")).unwrap();
        fs::write(
            temp.path().join("src/old/deeper/gone.ts"),
            "// @ts-nocheck\n// Written by compact-test. Do not edit.\nexport {};\n",
        )
        .unwrap();
        write_types(temp.path()).unwrap();
        assert!(!temp.path().join("src/old").exists());
        assert!(temp.path().join("src").is_dir());
    }

    #[test]
    fn the_types_set_is_the_sources_plus_index() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("types/compact-simulator");
        write_types(&dir).unwrap();
        let mut expected: Vec<String> = sources()
            .iter()
            .map(|source| format!("src/{}", source.path))
            .collect();
        expected.push("index.ts".to_owned());
        expected.sort();
        assert_eq!(listing(&dir), expected);
    }

    #[test]
    fn each_written_source_is_the_header_and_the_source() {
        let temp = tempfile::tempdir().unwrap();
        write_types(temp.path()).unwrap();
        for source in sources() {
            let text = fs::read_to_string(temp.path().join("src").join(source.path)).unwrap();
            let rest = text
                .strip_prefix("// @ts-nocheck\n// Written by compact-test. Do not edit.\n")
                .unwrap_or_else(|| panic!("{}: no header", source.path));
            assert!(rest == source.text, "{} differs", source.path);
        }
        assert_eq!(
            fs::read_to_string(temp.path().join("index.ts")).unwrap(),
            "// Written by compact-test. Do not edit.\n\
             import type {} from '@midnightntwrk/compact-runtime-v1';\n\
             export * from './src/index.js';\n"
        );
    }

    #[test]
    fn every_source_path_stays_inside_the_target() {
        for source in sources() {
            assert!(
                !source.path.starts_with('/')
                    && !source.path.contains('\\')
                    && source
                        .path
                        .split('/')
                        .all(|part| !matches!(part, "" | "." | "..")),
                "{}",
                source.path
            );
        }
    }

    #[test]
    fn rewriting_types_leaves_only_the_current_set() {
        let temp = tempfile::tempdir().unwrap();
        write_types(temp.path()).unwrap();
        let first = listing(temp.path());
        let index = fs::read(temp.path().join("src/index.ts")).unwrap();
        fs::write(
            temp.path().join("src/old.ts"),
            "// @ts-nocheck\n// Written by compact-test. Do not edit.\nexport {};\n",
        )
        .unwrap();
        fs::write(
            temp.path().join("src/index.ts"),
            "// Written by compact-test. Do not edit.\n",
        )
        .unwrap();
        write_types(temp.path()).unwrap();
        assert_eq!(listing(temp.path()), first);
        assert_eq!(fs::read(temp.path().join("src/index.ts")).unwrap(), index);
    }

    #[test]
    fn a_file_without_the_header_is_never_overwritten() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("src")).unwrap();
        fs::write(temp.path().join("src/index.ts"), "export const mine = 1;\n").unwrap();
        assert_eq!(refused_path(temp.path()), temp.path().join("src/index.ts"));
        assert_eq!(listing(temp.path()), ["src/index.ts"]);
        assert_eq!(
            fs::read_to_string(temp.path().join("src/index.ts")).unwrap(),
            "export const mine = 1;\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn write_types_refuses_a_symlink_in_the_target() {
        let temp = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let dir = temp.path().join("types");
        fs::create_dir(&dir).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), dir.join("src")).unwrap();
        assert_eq!(refused_path(&dir), dir.join("src"));
        assert!(listing(elsewhere.path()).is_empty());
        assert!(!dir.join("index.ts").exists());

        let link = temp.path().join("link");
        std::os::unix::fs::symlink(elsewhere.path(), &link).unwrap();
        for spelling in ["link", "link/", "link/."] {
            assert_eq!(
                refused_path(&temp.path().join(spelling)),
                link,
                "{spelling}"
            );
        }
        assert!(listing(elsewhere.path()).is_empty());
        assert_eq!(
            write_types(&link).unwrap_err().to_string(),
            format!(
                "cannot write types into {}: {} is a symlink",
                link.display(),
                link.display()
            )
        );
    }
}
