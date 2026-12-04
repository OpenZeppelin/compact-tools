//! The command line, turned into [`RunOptions`] together with what the binary read from
//! the host. Parsing the process's own arguments is left to the binary.

use std::num::NonZeroUsize;
use std::path::PathBuf;

use clap::{Parser, ValueEnum};

use crate::RunOptions;

/// `compact-test [OPTIONS] [FILTER]...`
#[derive(Debug, Parser)]
#[command(
    name = "compact-test",
    version,
    about = "Runs TypeScript spec files in compact-engine, in place of vitest"
)]
pub struct Cli {
    /// Run only files whose root-relative path contains one of these.
    #[arg(value_name = "FILTER")]
    pub filters: Vec<String>,

    /// Where `compact.toml` discovery starts [default: the current directory].
    #[arg(long, value_name = "DIR")]
    pub root: Option<PathBuf>,

    /// Exit 0 when no file matches, or no test matches `--test-name-pattern`.
    #[arg(long)]
    pub pass_with_no_tests: bool,

    /// When to colour the output.
    #[arg(long, value_enum, default_value_t = ColorWhen::Auto, value_name = "WHEN")]
    pub color: ColorWhen,
}

/// The `--color` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ColorWhen {
    /// When stdout is a terminal and `NO_COLOR` is unset.
    Auto,
    /// Always.
    Always,
    /// Never.
    Never,
}

/// What the binary read from the process, the only process state a run depends on.
#[derive(Clone, Debug)]
pub struct Host {
    /// The invocation directory.
    pub cwd: PathBuf,
    /// The environment, minus variables that are not UTF-8.
    pub env: Vec<(String, String)>,
    /// Whether stdout is a terminal.
    pub stdout_is_terminal: bool,
    /// The CPUs available to the process.
    pub cpus: NonZeroUsize,
    /// The OS temp directory.
    pub temp_dir: PathBuf,
}

impl Cli {
    /// The run these arguments ask for on `host`.
    #[must_use]
    pub fn options(&self, host: Host) -> RunOptions {
        let start = match &self.root {
            Some(root) => host.cwd.join(root),
            None => host.cwd.clone(),
        };
        let mut options = RunOptions::new(start, host.cwd, host.temp_dir);
        options.ci = is_ci(&host.env);
        options.color = match self.color {
            ColorWhen::Always => true,
            ColorWhen::Never => false,
            ColorWhen::Auto => host.stdout_is_terminal && var(&host.env, "NO_COLOR").is_none(),
        };
        options.filters.clone_from(&self.filters);
        options.env = host.env;
        options
    }
}

fn var<'a>(env: &'a [(String, String)], name: &str) -> Option<&'a str> {
    env.iter()
        .rev()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// `CI` set to anything but empty, `false` or `0`, as vitest reads it.
fn is_ci(env: &[(String, String)]) -> bool {
    var(env, "CI").is_some_and(|value| !matches!(value, "" | "false" | "0"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(env: &[(&str, &str)], terminal: bool) -> Host {
        Host {
            cwd: PathBuf::from("/work"),
            env: env
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            stdout_is_terminal: terminal,
            cpus: NonZeroUsize::MIN,
            temp_dir: PathBuf::from("/tmp"),
        }
    }

    fn parse(args: &[&str]) -> Cli {
        Cli::try_parse_from(std::iter::once("compact-test").chain(args.iter().copied())).unwrap()
    }

    #[test]
    fn ci_is_set_unless_empty_false_or_zero() {
        for (value, expected) in [
            ("true", true),
            ("1", true),
            ("", false),
            ("false", false),
            ("0", false),
        ] {
            assert_eq!(
                parse(&[]).options(host(&[("CI", value)], false)).ci,
                expected,
                "{value:?}"
            );
        }
        assert!(!parse(&[]).options(host(&[], false)).ci);
    }

    #[test]
    fn auto_colour_needs_a_terminal_and_no_no_color() {
        assert!(parse(&[]).options(host(&[], true)).color);
        assert!(!parse(&[]).options(host(&[("NO_COLOR", "1")], true)).color);
        assert!(!parse(&[]).options(host(&[], false)).color);
        assert!(
            parse(&["--color", "always"])
                .options(host(&[], false))
                .color
        );
        assert!(!parse(&["--color", "never"]).options(host(&[], true)).color);
    }

    #[test]
    fn the_host_env_and_filters_reach_the_options() {
        let options =
            parse(&["unit/", "Signers"]).options(host(&[("MIDNIGHT_BACKEND", "dry")], false));
        assert_eq!(options.filters, ["unit/", "Signers"]);
        assert_eq!(
            options.env,
            [("MIDNIGHT_BACKEND".to_owned(), "dry".to_owned())]
        );
        assert_eq!(options.start, PathBuf::from("/work"));
    }
}
