//! `@openzeppelin/compact-simulator`, embedded for `compact-test`: the package's
//! TypeScript sources, each served as its own built-in module, plus the types set a
//! project type-checks its specs against.
//!
//! The sources are the package's files, read at build time: there is no second copy of
//! the simulator logic. `package` holds every path into the package but the build
//! script's, and `types` writes the types set.

#![forbid(unsafe_code)]

mod package;
mod types;
#[cfg(test)]
mod version;

use std::path::PathBuf;
use std::sync::OnceLock;

pub use types::write_types;

/// The specifier specs import.
pub const SPECIFIER: &str = "@openzeppelin/compact-simulator";

/// Prefix of the per-file built-ins: `compact-simulate/internal/<path under src>`. Only
/// other built-ins import these names.
pub const INTERNAL_PREFIX: &str = "compact-simulate/internal/";

/// The `version` of the embedded package's `package.json`. The embedded sources can be
/// ahead of the npm release that shares this number.
pub const VERSION: &str = env!("COMPACT_SIMULATOR_VERSION");

/// One embedded TypeScript source.
#[derive(Debug)]
pub struct Source {
    /// The path under the package's `src`, `/`-separated, relative, with no `..`.
    pub path: &'static str,
    /// The file's text, byte for byte.
    pub text: &'static str,
}

/// The embedded sources, type tests excluded, in byte order of their paths. They are
/// exactly the package's `src` files.
#[must_use]
pub fn sources() -> &'static [Source] {
    package::SOURCES
}

/// One built-in module: its specifier and its JavaScript.
#[derive(Debug)]
pub struct Builtin {
    /// The specifier it is served for.
    pub specifier: String,
    /// Its source with the types erased in place, so frames name `.ts` positions.
    pub source: String,
}

/// The entry, [`SPECIFIER`], and one built-in per source at [`INTERNAL_PREFIX`] plus its
/// path. The entry re-exports `index.ts`, so every spelling of a source is one module.
/// Stripped once per process; the text never changes after.
///
/// # Errors
/// [`Error::Strip`] for the first source that needs more than type erasure. Nothing is
/// served then.
pub fn builtins() -> Result<&'static [Builtin], Error> {
    static BUILTINS: OnceLock<Vec<Builtin>> = OnceLock::new();
    if let Some(builtins) = BUILTINS.get() {
        return Ok(builtins);
    }
    let stripped = strip_all(sources())?;
    Ok(BUILTINS.get_or_init(|| stripped))
}

/// The entry, then each source stripped, or the first failure.
fn strip_all(sources: &[Source]) -> Result<Vec<Builtin>, Error> {
    let mut builtins = Vec::with_capacity(sources.len() + 1);
    builtins.push(Builtin {
        specifier: SPECIFIER.to_owned(),
        source: format!("export * from '{INTERNAL_PREFIX}index.ts';\n"),
    });
    for source in sources {
        let specifier = format!("{INTERNAL_PREFIX}{}", source.path);
        let code =
            compact_engine::strip_types(&specifier, source.text).map_err(|error| Error::Strip {
                path: source.path,
                source: Box::new(error),
            })?;
        builtins.push(Builtin {
            specifier,
            source: code,
        });
    }
    Ok(builtins)
}

/// Why the simulator cannot be served or its types written.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A source needs more than type erasure, or does not parse.
    #[error("cannot strip {path}")]
    Strip {
        /// The source's path under `src`.
        path: &'static str,
        /// The engine's reason. Boxed: the engine's error is large.
        #[source]
        source: Box<compact_engine::EngineError>,
    },
    /// A types file or directory cannot be written, read or removed.
    #[error("cannot write {}", path.display())]
    Write {
        /// The path that failed.
        path: PathBuf,
        /// What the OS said.
        #[source]
        source: std::io::Error,
    },
    /// The types target holds something the write must not touch. Nothing was written.
    #[error("cannot write types into {}: {} {reason}", dir.display(), path.display())]
    Refused {
        /// The target directory.
        dir: PathBuf,
        /// The offending path at or under it.
        path: PathBuf,
        /// What is wrong with it, such as `is a symlink`.
        reason: &'static str,
    },
}

/// Compiles the README's `no_run` example.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeExample;

#[cfg(test)]
mod tests {
    use super::*;

    /// Every file under `dir`, `/`-separated and relative to it, in byte order.
    fn listing(dir: &std::path::Path) -> Vec<String> {
        let mut files = Vec::new();
        let mut pending = vec![dir.to_owned()];
        while let Some(at) = pending.pop() {
            for entry in std::fs::read_dir(&at).unwrap() {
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

    #[test]
    fn sources_are_the_package_directory_without_type_tests() {
        let expected: Vec<String> = listing(&package::package_dir().join("src"))
            .into_iter()
            .filter(|path| !path.ends_with(".type-test.ts"))
            .collect();
        let paths: Vec<&str> = sources().iter().map(|source| source.path).collect();
        assert_eq!(paths, expected);
    }

    #[test]
    fn each_source_is_the_package_file_byte_for_byte() {
        let src = package::package_dir().join("src");
        for source in sources() {
            let text = std::fs::read_to_string(src.join(source.path)).unwrap();
            assert!(text == source.text, "{} differs", source.path);
        }
    }

    #[test]
    fn version_is_the_package_json_version() {
        let package: serde_json::Value = serde_json::from_str(package::PACKAGE_JSON).unwrap();
        assert_eq!(package["version"], VERSION);
    }

    #[test]
    fn builtin_names_follow_the_source_paths() {
        let builtins = builtins().unwrap();
        assert_eq!(builtins[0].specifier, SPECIFIER);
        assert_eq!(
            builtins[0].source,
            "export * from 'compact-simulate/internal/index.ts';\n"
        );
        let names: Vec<&str> = builtins[1..]
            .iter()
            .map(|builtin| builtin.specifier.as_str())
            .collect();
        let expected: Vec<String> = sources()
            .iter()
            .map(|source| format!("compact-simulate/internal/{}", source.path))
            .collect();
        assert_eq!(names, expected);
        for name in names {
            assert!(
                name != "vitest" && !name.starts_with("compact-test/"),
                "{name}"
            );
        }
    }

    #[test]
    fn every_source_strips_in_place() {
        for (builtin, source) in builtins().unwrap()[1..].iter().zip(sources()) {
            let offsets =
                |text: &str| -> Vec<usize> { text.match_indices('\n').map(|(at, _)| at).collect() };
            assert_eq!(builtin.source.len(), source.text.len(), "{}", source.path);
            assert_eq!(
                offsets(&builtin.source),
                offsets(source.text),
                "{}",
                source.path
            );
        }
    }

    #[test]
    fn a_source_that_needs_code_fails_naming_its_path() {
        let sources = [
            Source {
                path: "ok.ts",
                text: "export const a: number = 1;\n",
            },
            Source {
                path: "enum.ts",
                text: "export enum E { A }\n",
            },
        ];
        let error = strip_all(&sources).unwrap_err();
        assert!(
            matches!(
                error,
                Error::Strip {
                    path: "enum.ts",
                    ..
                }
            ),
            "{error:?}"
        );
        assert_eq!(error.to_string(), "cannot strip enum.ts");
    }
}
