//! The command line, turned into [`RunOptions`] together with what the binary read from
//! the host. Parsing the process's own arguments is left to the binary.

use std::num::NonZeroUsize;
use std::path::PathBuf;

use clap::{Parser, ValueEnum};

use crate::RunOptions;

/// The default worker count's ceiling: each runtime costs tens of MiB.
const MAX_DEFAULT_JOBS: NonZeroUsize = NonZeroUsize::new(8).expect("8 is not zero");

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

    /// Run only tests whose `ancestor > title` matches this JS regular expression.
    #[arg(short = 't', long, value_name = "REGEX")]
    pub test_name_pattern: Option<String>,

    /// Files run at once [default: the CPU count, at most 8].
    #[arg(short = 'j', long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    pub jobs: Option<u32>,

    /// Test timeout in ms, over `[test] test_timeout`.
    #[arg(long, value_name = "MS", value_parser = timeout)]
    pub test_timeout: Option<u32>,

    /// Hook timeout in ms, over `[test] hook_timeout`.
    #[arg(long, value_name = "MS", value_parser = timeout)]
    pub hook_timeout: Option<u32>,

    /// Where `compact.toml` discovery starts [default: the current directory].
    #[arg(long, value_name = "DIR")]
    pub root: Option<PathBuf>,

    /// Also write the JSON report to this file; `-` writes it to stdout instead of the
    /// terminal report.
    #[arg(long, value_name = "PATH")]
    pub json: Option<PathBuf>,

    /// Exit 0 when no file matches, or no test matches `--test-name-pattern`.
    #[arg(long)]
    pub pass_with_no_tests: bool,

    /// When to colour the output.
    #[arg(long, value_enum, default_value_t = ColorWhen::Auto, value_name = "WHEN")]
    pub color: ColorWhen,

    /// Write the built-in simulator's types into this directory and exit, reading no
    /// config and running no spec.
    #[arg(long, value_name = "DIR", exclusive = true)]
    pub write_types: Option<PathBuf>,
}

/// The `--color` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ColorWhen {
    /// When stdout is a terminal and `NO_COLOR` is unset or empty.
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
        options.jobs = self
            .jobs
            .and_then(|jobs| NonZeroUsize::new(usize::try_from(jobs).ok()?))
            .unwrap_or_else(|| host.cpus.min(MAX_DEFAULT_JOBS));
        options.color = match self.color {
            ColorWhen::Always => true,
            ColorWhen::Never => false,
            // An empty `NO_COLOR` counts as unset, as no-color.org specifies.
            ColorWhen::Auto => {
                host.stdout_is_terminal && var(&host.env, "NO_COLOR").is_none_or(str::is_empty)
            }
        };
        options.filters.clone_from(&self.filters);
        options
            .test_name_pattern
            .clone_from(&self.test_name_pattern);
        options.test_timeout = self.test_timeout;
        options.hook_timeout = self.hook_timeout;
        options.env = host.env;
        options
    }
}

/// A timeout flag: 1 to 2,147,483,647 ms, as `setTimeout` takes.
fn timeout(text: &str) -> Result<u32, String> {
    text.parse::<i64>()
        .ok()
        .and_then(crate::config::timeout)
        .ok_or_else(|| format!("must be 1 to {} ms", crate::config::MAX_TIMEOUT_MS))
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
        assert!(parse(&[]).options(host(&[("NO_COLOR", "")], true)).color);
        assert!(!parse(&[]).options(host(&[], false)).color);
        assert!(
            parse(&["--color", "always"])
                .options(host(&[], false))
                .color
        );
        assert!(!parse(&["--color", "never"]).options(host(&[], true)).color);
    }

    #[test]
    fn jobs_default_to_the_cpu_count_at_most_eight() {
        let with_cpus = |cpus: usize, args: &[&str]| {
            let mut host = host(&[], false);
            host.cpus = NonZeroUsize::new(cpus).unwrap();
            parse(args).options(host).jobs.get()
        };
        assert_eq!(with_cpus(16, &[]), 8);
        assert_eq!(with_cpus(2, &[]), 2);
        assert_eq!(with_cpus(16, &["-j", "12"]), 12);
        assert!(Cli::try_parse_from(["compact-test", "--jobs", "0"]).is_err());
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
