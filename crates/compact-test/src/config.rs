//! The `[test]` table of `compact.toml`, and the walk up from the start directory that
//! finds it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use globset::GlobBuilder;
use serde::Deserialize;

use crate::discover::{DEFAULT_EXCLUDE, DEFAULT_INCLUDE};
use crate::error::Error;

pub const CONFIG_FILE_NAME: &str = "compact.toml";

/// `setTimeout`'s largest delay.
pub const MAX_TIMEOUT_MS: i64 = 2_147_483_647;

/// The run settings a `[test]` table gives, or the defaults.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TestConfig {
    /// Where globs resolve: the directory of the `compact.toml` with the `[test]` table,
    /// else the start directory.
    pub root: PathBuf,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub test_timeout: Option<u32>,
    pub hook_timeout: Option<u32>,
    /// Set on top of the given environment.
    pub env: Vec<(String, String)>,
    pub simulator: Simulator,
}

/// Which `@openzeppelin/compact-simulator` specs get: `[test] simulator`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Simulator {
    /// No key: the built-in, with a notice when an installed copy is shadowed.
    Default,
    /// `"builtin"`: the built-in, a decision, so no notice.
    Builtin,
    /// `"installed"`: no simulator built-in; the package resolves from `node_modules`.
    Installed,
}

impl TestConfig {
    fn defaults(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            include: DEFAULT_INCLUDE.iter().map(|g| (*g).to_owned()).collect(),
            exclude: DEFAULT_EXCLUDE.iter().map(|g| (*g).to_owned()).collect(),
            test_timeout: None,
            hook_timeout: None,
            env: Vec::new(),
            simulator: Simulator::Default,
        }
    }
}

#[derive(Deserialize)]
struct Document {
    test: Option<Table>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    include: Option<Vec<String>>,
    exclude: Option<Vec<String>>,
    test_timeout: Option<i64>,
    hook_timeout: Option<i64>,
    env: Option<BTreeMap<String, String>>,
    simulator: Option<String>,
}

/// Walks up from `start` to the first `compact.toml`. With a `[test]` table its directory
/// is the root; without one, or with no file at all, `start` is the root and the defaults
/// apply. A `[test]` table further up is never read.
///
/// # Errors
/// The first file found cannot be read or parsed, or its `[test]` table is invalid.
pub(crate) fn discover(start: &Path) -> Result<TestConfig, Error> {
    let Some(path) = start
        .ancestors()
        .map(|dir| dir.join(CONFIG_FILE_NAME))
        .find(|path| path.is_file())
    else {
        return Ok(TestConfig::defaults(start));
    };
    let text = std::fs::read_to_string(&path).map_err(|source| Error::ConfigRead {
        path: path.clone(),
        source,
    })?;
    let document: Document = toml::from_str(&text).map_err(|source| Error::ConfigParse {
        path: path.clone(),
        source: Box::new(source),
    })?;
    match document.test {
        None => Ok(TestConfig::defaults(start)),
        Some(table) => {
            let root = path.parent().unwrap_or(start).to_owned();
            validate(&path, &root, table)
        }
    }
}

fn validate(path: &Path, root: &Path, table: Table) -> Result<TestConfig, Error> {
    let invalid = |reason: String| Error::ConfigInvalid {
        path: path.to_owned(),
        reason,
    };
    let mut config = TestConfig::defaults(root);
    if let Some(include) = table.include {
        if include.is_empty() {
            return Err(invalid("[test] include is empty".to_owned()));
        }
        config.include = include;
    }
    if let Some(exclude) = table.exclude {
        config.exclude = exclude;
    }
    for glob in config.include.iter().chain(&config.exclude) {
        if GlobBuilder::new(glob)
            .literal_separator(true)
            .build()
            .is_err()
        {
            return Err(invalid(format!("invalid glob \"{glob}\"")));
        }
    }
    config.test_timeout = table
        .test_timeout
        .map(|ms| timeout(ms).ok_or_else(|| invalid(range_message("test_timeout"))))
        .transpose()?;
    config.hook_timeout = table
        .hook_timeout
        .map(|ms| timeout(ms).ok_or_else(|| invalid(range_message("hook_timeout"))))
        .transpose()?;
    for (key, value) in table.env.unwrap_or_default() {
        if key.is_empty() || key.contains(['=', '\0']) {
            return Err(invalid(format!("[test.env] key {key:?} is invalid")));
        }
        config.env.push((key, value));
    }
    config.simulator = match table.simulator.as_deref() {
        None => Simulator::Default,
        Some("builtin") => Simulator::Builtin,
        Some("installed") => Simulator::Installed,
        Some(other) => {
            return Err(invalid(format!(
                "[test] simulator must be \"builtin\" or \"installed\", not {other:?}"
            )));
        }
    };
    Ok(config)
}

/// A timeout in 1 to 2,147,483,647 ms.
pub(crate) fn timeout(ms: i64) -> Option<u32> {
    if (1..=MAX_TIMEOUT_MS).contains(&ms) {
        u32::try_from(ms).ok()
    } else {
        None
    }
}

fn range_message(key: &str) -> String {
    format!("[test] {key} must be 1 to {MAX_TIMEOUT_MS} ms")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir_with(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }

    fn error(text: &str) -> String {
        let dir = dir_with(&[("compact.toml", text)]);
        let error = discover(dir.path()).unwrap_err();
        let mut message = error.to_string();
        let mut source = std::error::Error::source(&error);
        while let Some(inner) = source {
            message = format!("{message}: {inner}");
            source = inner.source();
        }
        message.replace(&dir.path().display().to_string(), "<dir>")
    }

    #[test]
    fn no_compact_toml_gives_the_defaults_at_the_start_directory() {
        let dir = dir_with(&[]);
        let config = discover(dir.path()).unwrap();
        assert_eq!(config, TestConfig::defaults(dir.path()));
    }

    #[test]
    fn the_first_compact_toml_found_decides_the_root() {
        let dir = dir_with(&[
            ("outer/compact.toml", "[test]\ninclude = [\"nothing/**\"]\n"),
            ("outer/inner/compact.toml", "[profile]\nsrc_dir = \"src\"\n"),
            ("outer/inner/deep/.keep", ""),
        ]);
        let deep = dir.path().join("outer/inner/deep");
        assert_eq!(discover(&deep).unwrap(), TestConfig::defaults(&deep));
        let outer = discover(&dir.path().join("outer")).unwrap();
        assert_eq!(outer.root, dir.path().join("outer"));
        assert_eq!(outer.include, ["nothing/**"]);
    }

    #[test]
    fn a_test_table_sets_globs_timeouts_and_env() {
        let dir = dir_with(&[(
            "compact.toml",
            "[test]\ninclude = [\"src/**/*.test.ts\"]\nexclude = [\"src/archive/**\"]\n\
             test_timeout = 60000\nhook_timeout = 1\n\n[test.env]\nMIDNIGHT_BACKEND = \"dry\"\n",
        )]);
        let config = discover(&dir.path().join("src/deeper")).unwrap();
        assert_eq!(config.root, dir.path());
        assert_eq!(config.include, ["src/**/*.test.ts"]);
        assert_eq!(config.exclude, ["src/archive/**"]);
        assert_eq!(config.test_timeout, Some(60_000));
        assert_eq!(config.hook_timeout, Some(1));
        assert_eq!(
            config.env,
            [("MIDNIGHT_BACKEND".to_owned(), "dry".to_owned())]
        );
    }

    #[test]
    fn every_invalid_config_is_an_error_naming_the_file() {
        let cases = [
            ("[[", "cannot parse config <dir>/compact.toml"),
            (
                "[test]\nnope = 1\n",
                "cannot parse config <dir>/compact.toml",
            ),
            ("[test.x]\n", "cannot parse config <dir>/compact.toml"),
            (
                "[test]\ninclude = \"a\"\n",
                "cannot parse config <dir>/compact.toml",
            ),
            (
                "[test]\ntest_timeout = \"5\"\n",
                "cannot parse config <dir>/compact.toml",
            ),
            (
                "[test]\ntest_timeout = 5.5\n",
                "cannot parse config <dir>/compact.toml",
            ),
            (
                "[test]\ninclude = []\n",
                "config <dir>/compact.toml: [test] include is empty",
            ),
            (
                "[test]\ninclude = [\"a/[\"]\n",
                "config <dir>/compact.toml: invalid glob \"a/[\"",
            ),
            (
                "[test]\nexclude = [\"a/[\"]\n",
                "config <dir>/compact.toml: invalid glob \"a/[\"",
            ),
            (
                "[test]\ntest_timeout = 0\n",
                "config <dir>/compact.toml: [test] test_timeout must be 1 to 2147483647 ms",
            ),
            (
                "[test]\ntest_timeout = -1\n",
                "config <dir>/compact.toml: [test] test_timeout must be 1 to 2147483647 ms",
            ),
            (
                "[test]\nhook_timeout = 2147483648\n",
                "config <dir>/compact.toml: [test] hook_timeout must be 1 to 2147483647 ms",
            ),
            (
                "[test.env]\n\"\" = \"x\"\n",
                "config <dir>/compact.toml: [test.env] key \"\" is invalid",
            ),
            (
                "[test.env]\n\"A=B\" = \"x\"\n",
                "config <dir>/compact.toml: [test.env] key \"A=B\" is invalid",
            ),
            (
                "[test.env]\nA = 1\n",
                "cannot parse config <dir>/compact.toml",
            ),
            (
                "[test.env]\nA = true\n",
                "cannot parse config <dir>/compact.toml",
            ),
            (
                "[test.env]\nA = { b = \"c\" }\n",
                "cannot parse config <dir>/compact.toml",
            ),
            (
                "[test]\nsimulator = \"Builtin\"\n",
                "config <dir>/compact.toml: [test] simulator must be \"builtin\" or \"installed\", not \"Builtin\"",
            ),
            (
                "[test]\nsimulator = true\n",
                "cannot parse config <dir>/compact.toml",
            ),
        ];
        for (text, expected) in cases {
            let message = error(text);
            assert!(message.starts_with(expected), "{text:?}: {message}");
        }
    }

    #[test]
    fn the_simulator_key_tells_absent_from_an_explicit_builtin() {
        let simulator = |text: &str| {
            let dir = dir_with(&[("compact.toml", text)]);
            discover(dir.path()).unwrap().simulator
        };
        assert_eq!(simulator(""), Simulator::Default);
        assert_eq!(simulator("[test]\n"), Simulator::Default);
        assert_eq!(
            simulator("[test]\nsimulator = \"builtin\"\n"),
            Simulator::Builtin
        );
        assert_eq!(
            simulator("[test]\nsimulator = \"installed\"\n"),
            Simulator::Installed
        );
    }

    #[test]
    fn an_env_key_holding_nul_is_invalid() {
        let message = error("[test.env]\n\"A\\u0000\" = \"x\"\n");
        assert!(message.contains("[test.env] key"), "{message}");
    }

    #[test]
    fn a_compact_toml_without_a_test_table_must_still_parse() {
        let message = error("[profile\n");
        assert!(message.starts_with("cannot parse config"), "{message}");
    }
}
