//! Spec file discovery: include and exclude globs under the root, then positional filters.

use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use walkdir::WalkDir;

use crate::error::Error;

/// vitest's default include, less the extensions the engine cannot run as a spec.
pub const DEFAULT_INCLUDE: &[&str] = &["**/*.{test,spec}.{ts,mts,js,mjs}"];

/// vitest's default exclude.
pub const DEFAULT_EXCLUDE: &[&str] = &["**/node_modules/**", "**/.git/**"];

/// One spec file to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SpecFile {
    /// Absolute path.
    pub path: PathBuf,
    /// Relative to the root, `/`-separated.
    pub relative: String,
}

/// The spec files of a run, and the symlinks skipped on the way.
#[derive(Debug, Default)]
pub(crate) struct Discovered {
    pub files: Vec<SpecFile>,
    /// Relative to the root, `/`-separated: each link that could hold a spec of the run.
    pub skipped_symlinks: Vec<String>,
}

/// Every file under `root` that an `include` glob matches and no `exclude` glob does, kept
/// when its relative path contains one of `filters` (all files when there is none). Sorted
/// by the relative path's bytes. Symlinks are not followed: see `could_hold_a_spec`.
pub(crate) fn discover(
    root: &Path,
    include: &[String],
    exclude: &[String],
    filters: &[String],
) -> Result<Discovered, Error> {
    let include = glob_set(include)?;
    let exclude = glob_set(exclude)?;
    let filters: Vec<String> = filters.iter().map(|f| normalise_filter(root, f)).collect();
    std::fs::read_dir(root).map_err(|source| Error::Root {
        path: root.to_owned(),
        source,
    })?;
    let walk = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            // A directory is pruned when the exclude set matches anything inside it.
            !entry.file_type().is_dir()
                || entry.depth() == 0
                || !exclude.is_match(relative(root, entry.path()) + "/\0")
        });
    let keeps = |relative: &str| {
        include.is_match(relative)
            && !exclude.is_match(relative)
            && (filters.is_empty() || filters.iter().any(|f| relative.contains(f.as_str())))
    };
    let mut found = Discovered::default();
    for entry in walk.flatten() {
        let relative = relative(root, entry.path());
        if entry.path_is_symlink() {
            if could_hold_a_spec(entry.path(), &relative, &keeps, &exclude, &filters) {
                found.skipped_symlinks.push(relative);
            }
            continue;
        }
        if entry.file_type().is_file() && keeps(&relative) {
            found.files.push(SpecFile {
                path: entry.into_path(),
                relative,
            });
        }
    }
    found.files.sort_by(|a, b| a.relative.cmp(&b.relative));
    found.skipped_symlinks.sort();
    Ok(found)
}

/// Whether the symlink at `path` could hold a spec of the run if followed: a link to a
/// file, or a broken link, that `keeps` would run; or a link to a directory that `exclude`
/// keeps and, when there are filters, one names it or a path under it.
fn could_hold_a_spec(
    path: &Path,
    relative: &str,
    keeps: &dyn Fn(&str) -> bool,
    exclude: &GlobSet,
    filters: &[String],
) -> bool {
    if !path.is_dir() {
        return keeps(relative);
    }
    let inside = format!("{relative}/");
    !exclude.is_match(format!("{inside}\0"))
        && (filters.is_empty()
            || filters
                .iter()
                .any(|f| relative.contains(f.as_str()) || f.starts_with(&inside)))
}

fn glob_set(globs: &[String]) -> Result<GlobSet, Error> {
    let mut set = GlobSetBuilder::new();
    for glob in globs {
        let compiled = GlobBuilder::new(glob)
            .literal_separator(true)
            .build()
            .map_err(|source| Error::Glob {
                glob: glob.clone(),
                source,
            })?;
        set.add(compiled);
    }
    set.build().map_err(|source| Error::Glob {
        glob: globs.join(", "),
        source,
    })
}

/// `path` relative to `root`, with `/` separators.
fn relative(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// A filter as a root-relative substring: a leading `./` is dropped and an absolute path
/// under the root is made relative.
fn normalise_filter(root: &Path, filter: &str) -> String {
    let path = Path::new(filter);
    if path.is_absolute() {
        if let Ok(inside) = path.strip_prefix(root) {
            return relative(Path::new(""), inside);
        }
        return filter.to_owned();
    }
    filter.strip_prefix("./").unwrap_or(filter).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> (Vec<String>, Vec<String>) {
        (
            DEFAULT_INCLUDE.iter().map(|g| (*g).to_owned()).collect(),
            DEFAULT_EXCLUDE.iter().map(|g| (*g).to_owned()).collect(),
        )
    }

    fn tree(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for file in files {
            let path = dir.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        dir
    }

    fn found(root: &Path, filters: &[&str]) -> Vec<String> {
        let (include, exclude) = defaults();
        let filters: Vec<String> = filters.iter().map(|f| (*f).to_owned()).collect();
        discover(root, &include, &exclude, &filters)
            .unwrap()
            .files
            .into_iter()
            .map(|file| file.relative)
            .collect()
    }

    #[test]
    fn the_default_include_takes_only_runnable_extensions() {
        let dir = tree(&[
            "a.test.ts",
            "b.spec.mts",
            "c.test.js",
            "d.spec.mjs",
            "e.test.cjs",
            "f.test.cts",
            "g.test.jsx",
            "h.test.tsx",
            "helper.ts",
        ]);
        assert_eq!(
            found(dir.path(), &[]),
            ["a.test.ts", "b.spec.mts", "c.test.js", "d.spec.mjs"]
        );
    }

    #[test]
    fn the_default_exclude_drops_node_modules_and_git() {
        let dir = tree(&[
            "test/a.test.ts",
            "node_modules/pkg/b.test.ts",
            "deep/node_modules/c.test.ts",
            ".git/d.test.ts",
        ]);
        assert_eq!(found(dir.path(), &[]), ["test/a.test.ts"]);
    }

    #[test]
    fn an_exclude_glob_naming_a_file_drops_that_file() {
        let dir = tree(&["skipme.test.ts", "a/skipme.test.ts", "a/kept.test.ts"]);
        let (include, _) = defaults();
        let exclude = vec!["**/skipme.test.ts".to_owned()];
        let files = discover(dir.path(), &include, &exclude, &[]).unwrap().files;
        let relative: Vec<&str> = files.iter().map(|file| file.relative.as_str()).collect();
        assert_eq!(relative, ["a/kept.test.ts"]);
    }

    #[test]
    fn files_are_listed_in_byte_order_of_their_relative_path() {
        let dir = tree(&["a-b.test.ts", "a/b.test.ts", "B.test.ts"]);
        assert_eq!(
            found(dir.path(), &[]),
            ["B.test.ts", "a-b.test.ts", "a/b.test.ts"]
        );
    }

    #[test]
    fn a_filter_keeps_files_whose_path_contains_it() {
        let dir = tree(&[
            "test/unit/Signers.test.ts",
            "test/unit/Other.test.ts",
            "test/integration/Signers.test.ts",
        ]);
        assert_eq!(
            found(dir.path(), &["unit/"]),
            ["test/unit/Other.test.ts", "test/unit/Signers.test.ts"]
        );
        assert_eq!(
            found(dir.path(), &["./test/integration"]),
            ["test/integration/Signers.test.ts"]
        );
        let absolute = dir.path().join("test/unit/Other.test.ts");
        assert_eq!(
            found(dir.path(), &[absolute.to_str().unwrap()]),
            ["test/unit/Other.test.ts"]
        );
        assert!(found(dir.path(), &["nope"]).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn discovery_ends_on_a_symlink_loop() {
        let dir = tree(&["a.test.ts"]);
        std::os::unix::fs::symlink(".", dir.path().join("loop")).unwrap();
        assert_eq!(found(dir.path(), &[]), ["a.test.ts"]);
        let (include, exclude) = defaults();
        let skipped = discover(dir.path(), &include, &exclude, &[]).unwrap();
        assert_eq!(skipped.skipped_symlinks, ["loop"]);
    }

    #[test]
    fn an_unreadable_root_is_an_error() {
        let (include, exclude) = defaults();
        let error = discover(Path::new("/nonexistent-root"), &include, &exclude, &[]).unwrap_err();
        assert!(matches!(error, Error::Root { .. }), "{error:?}");
    }

    #[test]
    fn an_invalid_glob_is_an_error() {
        let error = discover(Path::new("/"), &["a/[".to_owned()], &[], &[]).unwrap_err();
        assert!(matches!(error, Error::Glob { .. }), "{error:?}");
    }
}
