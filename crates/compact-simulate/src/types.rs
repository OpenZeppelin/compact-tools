//! The types set: the embedded sources as TypeScript files behind a checked `index.ts`,
//! for a project that type-checks specs importing the package with no package installed.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::{Error, sources};

/// The line every written file carries: a file with it may be replaced or removed.
const MARK: &str = "// Written by compact-test. Do not edit.\n";

/// Keeps type errors inside the written sources (their Node and midnight-js imports) out
/// of the project's check.
const NO_CHECK: &str = "// @ts-nocheck\n";

/// Checked: a project without `@midnight-ntwrk/compact-runtime` fails to resolve it
/// instead of reading every runtime type as `any`.
const INDEX: &str =
    "import type {} from '@midnight-ntwrk/compact-runtime';\nexport * from './src/index.js';\n";

/// Writes the types set under `dir`: `index.ts`, and `src/<path>` for each of
/// [`sources`] with `// @ts-nocheck` and the written-by line above the source text.
/// A second run writes the same bytes.
///
/// `dir` must be absent, empty, or hold only files this function wrote. Those are
/// replaced, and the ones no longer in the set are removed. Any other file, or a
/// symlink, at or under `dir` stops the write before anything changes.
///
/// # Errors
/// [`Error::Write`] with the path that failed or was refused.
pub fn write_types(dir: &Path) -> Result<(), Error> {
    let mut written = Vec::new();
    collect_written(dir, &mut written)?;
    let set = types_set(dir);
    for (path, text) in &set {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| write_error(parent, source))?;
        }
        fs::write(path, text).map_err(|source| write_error(path, source))?;
    }
    let current: BTreeSet<&PathBuf> = set.iter().map(|(path, _)| path).collect();
    for stale in written.iter().filter(|path| !current.contains(path)) {
        fs::remove_file(stale).map_err(|source| write_error(stale, source))?;
    }
    Ok(())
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

/// The files at or under `path` that carry the written-by line. Anything else there is
/// refused.
fn collect_written(path: &Path, written: &mut Vec<PathBuf>) -> Result<(), Error> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(write_error(path, error)),
    };
    let kind = metadata.file_type();
    if kind.is_dir() {
        for entry in fs::read_dir(path).map_err(|source| write_error(path, source))? {
            let entry = entry.map_err(|source| write_error(path, source))?;
            collect_written(&entry.path(), written)?;
        }
        Ok(())
    } else if kind.is_file() && carries_mark(path)? {
        written.push(path.to_owned());
        Ok(())
    } else {
        Err(write_error(
            path,
            io::Error::new(
                io::ErrorKind::AlreadyExists,
                "compact-test did not write it; the types directory must hold only its files",
            ),
        ))
    }
}

fn carries_mark(path: &Path) -> Result<bool, Error> {
    let text = fs::read(path).map_err(|source| write_error(path, source))?;
    Ok(text.starts_with(MARK.as_bytes())
        || text.starts_with(format!("{NO_CHECK}{MARK}").as_bytes()))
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
            Error::Write { path, .. } => path,
            other => panic!("not a write error: {other:?}"),
        }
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
             import type {} from '@midnight-ntwrk/compact-runtime';\n\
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
        assert_eq!(refused_path(&link), link);
        assert!(listing(elsewhere.path()).is_empty());
    }
}
