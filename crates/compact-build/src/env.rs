//! The environment variables both binaries read.

use std::ffi::OsString;

use compact_toolchain::command::{DEFAULT_BINARY, SKIP_ZK_ENV};

/// Names the `compact` executable for the version calls, every compile, and the
/// in-process mock build when `COMPACT_MOCK_COMPACT_BIN` is unset.
pub const COMPACT_BIN_ENV: &str = "COMPACT_BUILD_COMPACT_BIN";

/// A `compact-mock` executable to spawn for the mock build instead of running it in process.
pub const MOCK_BINARY_ENV: &str = "COMPACT_MOCK_BINARY";

/// compact-mock's own name for the `compact` executable.
pub const MOCK_COMPACT_BIN_ENV: &str = compact_mock::build::COMPACT_BIN_ENV;

pub const NO_COLOR_ENV: &str = "NO_COLOR";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Env {
    /// `SKIP_ZK` is exactly `true`.
    pub skip_zk: bool,
    /// [`COMPACT_BIN_ENV`] when set and non-empty, else `compact`.
    pub compact_bin: OsString,
    /// [`MOCK_BINARY_ENV`] when set and non-empty.
    pub mock_binary: Option<OsString>,
    /// [`MOCK_COMPACT_BIN_ENV`] when set, empty included: compact-mock's clap `env` passes an
    /// empty value through as the executable.
    pub mock_compact_bin: Option<OsString>,
    /// `NO_COLOR` set and non-empty.
    pub no_color: bool,
}

impl Default for Env {
    fn default() -> Self {
        Self {
            skip_zk: false,
            compact_bin: OsString::from(DEFAULT_BINARY),
            mock_binary: None,
            mock_compact_bin: None,
            no_color: false,
        }
    }
}

impl Env {
    /// The only reader of the process environment; an empty value counts as unset, except
    /// for [`MOCK_COMPACT_BIN_ENV`].
    #[must_use]
    pub fn from_process() -> Self {
        Self::from_lookup(|name| std::env::var_os(name))
    }

    /// The snapshot `lookup` describes, read with the rules of [`Env::from_process`].
    #[must_use]
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<OsString>) -> Self {
        let non_empty = |name: &str| lookup(name).filter(|value| !value.is_empty());
        Self {
            skip_zk: lookup(SKIP_ZK_ENV).is_some_and(|value| value.to_str() == Some("true")),
            compact_bin: non_empty(COMPACT_BIN_ENV)
                .unwrap_or_else(|| OsString::from(DEFAULT_BINARY)),
            mock_binary: non_empty(MOCK_BINARY_ENV),
            mock_compact_bin: lookup(MOCK_COMPACT_BIN_ENV),
            no_color: non_empty(NO_COLOR_ENV).is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Env;
    use std::collections::HashMap;
    use std::ffi::OsString;

    fn env(vars: &[(&str, &str)]) -> Env {
        let vars: HashMap<String, OsString> = vars
            .iter()
            .map(|(name, value)| ((*name).to_owned(), OsString::from(value)))
            .collect();
        Env::from_lookup(|name| vars.get(name).cloned())
    }

    #[test]
    fn nothing_set_gives_the_defaults() {
        assert_eq!(env(&[]), Env::default());
    }

    #[test]
    fn skip_zk_counts_only_when_exactly_true() {
        assert!(env(&[("SKIP_ZK", "true")]).skip_zk);
        for value in ["TRUE", "1", "", " true", "true "] {
            assert!(!env(&[("SKIP_ZK", value)]).skip_zk, "{value:?}");
        }
    }

    #[test]
    fn empty_values_count_as_unset() {
        let read = env(&[
            ("COMPACT_BUILD_COMPACT_BIN", ""),
            ("COMPACT_MOCK_BINARY", ""),
            ("NO_COLOR", ""),
        ]);

        assert_eq!(read.compact_bin, OsString::from("compact"));
        assert_eq!(read.mock_binary, None);
        assert!(!read.no_color);
    }

    #[test]
    fn an_empty_compact_mock_compact_bin_is_kept_as_compact_mock_keeps_it() {
        assert_eq!(
            env(&[("COMPACT_MOCK_COMPACT_BIN", "")]).mock_compact_bin,
            Some(OsString::new())
        );
    }

    #[test]
    fn set_values_are_read() {
        let read = env(&[
            ("COMPACT_BUILD_COMPACT_BIN", "/bin/compact"),
            ("COMPACT_MOCK_BINARY", "mock"),
            ("COMPACT_MOCK_COMPACT_BIN", "alt"),
            ("NO_COLOR", "1"),
        ]);

        assert_eq!(read.compact_bin, OsString::from("/bin/compact"));
        assert_eq!(read.mock_binary, Some(OsString::from("mock")));
        assert_eq!(read.mock_compact_bin, Some(OsString::from("alt")));
        assert!(read.no_color);
    }
}
