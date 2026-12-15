//! `compact-test` command line entry point: the only code that reads the process.

#![forbid(unsafe_code)]

use std::io::{self, IsTerminal, Write};
use std::num::NonZeroUsize;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Parser;
use compact_test::cli::{Cli, Host};
use compact_test::report::default::DefaultReporter;
use compact_test::report::json;
use compact_test::{FileReport, FileStatus, Listener, RunReport, TestStatus};

/// Exit code for a usage, config or startup error, or a report that cannot be written.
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
    let cwd = std::env::current_dir().context("cannot read the current directory")?;
    if let Some(dir) = &cli.write_types {
        compact_simulate::write_types(&types_target(&cwd, dir)?)?;
        return Ok(0);
    }
    let host = Host {
        cwd,
        // A variable whose name or value is not UTF-8 cannot reach JS, so it is skipped.
        env: std::env::vars_os()
            .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
            .collect(),
        stdout_is_terminal: io::stdout().is_terminal(),
        cpus: std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN),
        temp_dir: temp_dir(),
    };
    let options = cli.options(host);
    let json_to_stdout = cli.json.as_deref() == Some(Path::new("-"));
    let report = if json_to_stdout {
        compact_test::run(&options, &mut Stderr(&mut ()))?
    } else {
        let mut reporter = DefaultReporter::new(io::stdout().lock(), options.color);
        let report = compact_test::run(&options, &mut Stderr(&mut reporter))?;
        reporter.summary(&report);
        report
    };
    if let Some(reason) = nothing_ran(cli, &report) {
        eprintln!("compact-test: {reason}");
    }
    if let Some(path) = &cli.json {
        write_json(path, &report, cli.pass_with_no_tests)?;
    }
    Ok(report.exit_code(cli.pass_with_no_tests))
}

/// Passes every event on to the report's listener and prints each skipped symlink and
/// the simulator notice on stderr, so a JSON report on stdout stays clean.
struct Stderr<'a>(&'a mut dyn Listener);

impl Listener for Stderr<'_> {
    fn started(&mut self, root: &Path) {
        self.0.started(root);
    }

    fn file_done(&mut self, file: &FileReport) {
        self.0.file_done(file);
    }

    fn skipped_symlink(&mut self, relative: &str) {
        eprintln!("compact-test: skipped symlink {relative} (symlinks are not followed)");
        self.0.skipped_symlink(relative);
    }

    fn simulator_shadowed(&mut self, installed: &Path, version: &str) {
        eprintln!(
            "compact-test: specs get the built-in {} {}; the installed {version} at {} is not loaded (set [test] simulator = \"installed\" to load it)",
            compact_simulate::SPECIFIER,
            compact_simulate::VERSION,
            installed.display()
        );
        self.0.simulator_shadowed(installed, version);
    }
}

/// The `--write-types` directory from `cwd`. Its leading `..` components climb from the
/// real `cwd`, as the OS would; `write_types` refuses a `..` after a name.
fn types_target(cwd: &Path, dir: &Path) -> Result<PathBuf> {
    let mut rest = dir.components().peekable();
    while rest.next_if_eq(&Component::CurDir).is_some() {}
    let mut base = cwd.to_owned();
    if rest.peek() == Some(&Component::ParentDir) {
        base = std::fs::canonicalize(cwd).context("cannot read the current directory")?;
    }
    while rest.next_if_eq(&Component::ParentDir).is_some() {
        base.pop();
    }
    Ok(base.join(rest.collect::<PathBuf>()))
}

/// The OS temp directory. An empty or relative `TMPDIR` is ignored for `/tmp`, std's own
/// default: it would put generated files in the working directory, usually the project.
fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir();
    if dir.is_absolute() {
        dir
    } else {
        PathBuf::from("/tmp")
    }
}

/// Why no test ran, when no file failed and the filters or `-t` selected nothing.
fn nothing_ran(cli: &Cli, report: &RunReport) -> Option<String> {
    if report.files.is_empty() {
        if cli.filters.is_empty() {
            return Some("no test file matched [test] include".to_owned());
        }
        return Some(format!(
            "no test file matched the filters: {}",
            cli.filters.join(", ")
        ));
    }
    let pattern = cli.test_name_pattern.as_deref()?;
    let ran_or_failed = report.files.iter().any(|file| {
        file.status() == FileStatus::Failed
            || file
                .tests
                .iter()
                .any(|test| matches!(test.status, TestStatus::Passed | TestStatus::Failed))
    });
    (!ran_or_failed).then(|| format!("no test matched -t {pattern:?}"))
}

/// A requested report that cannot be written is an error: a CI step reading it must never
/// see a green run without it.
fn write_json(path: &Path, report: &RunReport, pass_with_no_tests: bool) -> Result<()> {
    let mut text = serde_json::to_string_pretty(&json::to_json(report, pass_with_no_tests))?;
    text.push('\n');
    if path == Path::new("-") {
        let mut stdout = io::stdout().lock();
        stdout
            .write_all(text.as_bytes())
            .and_then(|()| stdout.flush())
            .context("cannot write the report to stdout")
    } else {
        std::fs::write(path, text)
            .with_context(|| format!("cannot write report {}", path.display()))
    }
}
