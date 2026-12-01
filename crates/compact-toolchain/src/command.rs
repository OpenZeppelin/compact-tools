//! The `compact` binary, `SKIP_ZK`, and `compact compile` argv.

use std::ffi::{OsStr, OsString};

/// The executable run when nothing names another.
pub const DEFAULT_BINARY: &str = "compact";

pub const SKIP_ZK_ENV: &str = "SKIP_ZK";

pub const SKIP_ZK_FLAG: &str = "--skip-zk";

/// Whether `SKIP_ZK` asks for `--skip-zk`. Only the exact value `true` does.
#[must_use]
pub fn skip_zk_from_env() -> bool {
    std::env::var(SKIP_ZK_ENV).is_ok_and(|value| value == "true")
}

/// The value of `var` when set and non-empty, else [`DEFAULT_BINARY`].
#[must_use]
pub fn binary_from_env(var: &str) -> OsString {
    std::env::var_os(var)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| OsString::from(DEFAULT_BINARY))
}

/// `compile [+<version>] <flags>... <source> <output>`. An empty `version` still adds a
/// bare `+`.
#[must_use]
pub fn compile_argv<F: AsRef<OsStr>>(
    version: Option<&str>,
    flags: &[F],
    source: &OsStr,
    output: &OsStr,
) -> Vec<OsString> {
    let mut argv = Vec::with_capacity(flags.len() + 4);
    argv.push(OsString::from("compile"));
    if let Some(version) = version {
        argv.push(OsString::from(format!("+{version}")));
    }
    argv.extend(flags.iter().map(|flag| flag.as_ref().to_owned()));
    argv.push(source.to_owned());
    argv.push(output.to_owned());
    argv
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_BINARY, SKIP_ZK_FLAG, binary_from_env, compile_argv};
    use std::ffi::{OsStr, OsString};

    fn strings(argv: &[OsString]) -> Vec<&str> {
        argv.iter()
            .map(|arg| arg.to_str().expect("the test argv is UTF-8"))
            .collect()
    }

    #[test]
    fn the_version_comes_first_and_the_paths_last() {
        let argv = compile_argv(
            Some("0.26.0"),
            &[SKIP_ZK_FLAG, "--vscode"],
            OsStr::new("src/A.compact"),
            OsStr::new("artifacts/A"),
        );

        assert_eq!(
            strings(&argv),
            [
                "compile",
                "+0.26.0",
                "--skip-zk",
                "--vscode",
                "src/A.compact",
                "artifacts/A"
            ]
        );
    }

    #[test]
    fn no_version_and_no_flags_leave_only_the_paths() {
        let argv = compile_argv(
            None,
            &[] as &[&OsStr],
            OsStr::new("A.compact"),
            OsStr::new("out"),
        );

        assert_eq!(strings(&argv), ["compile", "A.compact", "out"]);
    }

    #[test]
    fn an_empty_version_is_a_bare_plus() {
        let argv = compile_argv(
            Some(""),
            &[] as &[&OsStr],
            OsStr::new("A.compact"),
            OsStr::new("out"),
        );

        assert_eq!(strings(&argv), ["compile", "+", "A.compact", "out"]);
    }

    #[test]
    fn a_flag_holding_a_space_stays_one_argument() {
        let argv = compile_argv(None, &["a b"], OsStr::new("A.compact"), OsStr::new("out"));

        assert_eq!(strings(&argv), ["compile", "a b", "A.compact", "out"]);
    }

    #[test]
    fn an_unset_variable_names_the_default_binary() {
        assert_eq!(
            binary_from_env("COMPACT_TOOLCHAIN_TEST_UNSET_BINARY"),
            OsString::from(DEFAULT_BINARY)
        );
    }
}
