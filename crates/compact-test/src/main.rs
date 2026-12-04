//! `compact-test` command line entry point: the only code that reads the process.

#![forbid(unsafe_code)]

use std::io::{self, IsTerminal};
use std::num::NonZeroUsize;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Parser;
use compact_test::cli::{Cli, Host};
use compact_test::report::default::DefaultReporter;

/// Exit code for a usage, config or startup error.
const EXIT_ERROR: u8 = 2;

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(&cli) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("compact-test: {error:#}");
            ExitCode::from(EXIT_ERROR)
        }
    }
}

fn run(cli: &Cli) -> Result<u8> {
    let host = Host {
        cwd: std::env::current_dir().context("cannot read the current directory")?,
        // A variable whose name or value is not UTF-8 cannot reach JS, so it is skipped.
        env: std::env::vars_os()
            .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
            .collect(),
        stdout_is_terminal: io::stdout().is_terminal(),
        cpus: std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN),
        temp_dir: std::env::temp_dir(),
    };
    let options = cli.options(host);
    let mut reporter = DefaultReporter::new(io::stdout().lock(), options.color);
    let report = compact_test::run(&options, &mut reporter)?;
    reporter.summary(&report);
    Ok(report.exit_code(cli.pass_with_no_tests))
}
