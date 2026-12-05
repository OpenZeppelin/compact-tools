//! Helpers shared by the integration tests.

#![allow(dead_code, reason = "each test binary uses a subset")]

use std::path::{Path, PathBuf};

pub mod recorded;

use compact_test::{FileReport, RunOptions, RunReport, TestStatus};

/// `tests/fixtures/<name>`.
pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// Options for a run of `fixtures/<name>` with every host input pinned: an empty
/// environment, not CI, one job, no colour.
pub fn options(name: &str, temp_dir: &Path) -> RunOptions {
    let root = fixture(name);
    let mut options = RunOptions::new(&root, &root, temp_dir);
    options.env = Vec::new();
    options.ci = false;
    options.jobs = std::num::NonZeroUsize::MIN;
    options.color = false;
    options
}

/// Runs `options` through the library.
pub fn run_with(options: &RunOptions) -> RunReport {
    compact_test::run(options, &mut ()).unwrap()
}

/// Runs `fixtures/<name>` through the library with pinned options.
pub fn run(name: &str) -> RunReport {
    let temp = tempfile::tempdir().unwrap();
    run_with(&options(name, temp.path()))
}

/// The file whose relative path is `relative`.
pub fn file<'a>(report: &'a RunReport, relative: &str) -> &'a FileReport {
    report
        .files
        .iter()
        .find(|file| file.relative == relative)
        .unwrap_or_else(|| panic!("no file {relative} in {:?}", names(report)))
}

fn names(report: &RunReport) -> Vec<&str> {
    report
        .files
        .iter()
        .map(|file| file.relative.as_str())
        .collect()
}

/// Each test's `ancestor > title` with its status.
pub fn statuses(file: &FileReport) -> Vec<(String, TestStatus)> {
    file.tests
        .iter()
        .map(|test| (test.full_name(), test.status))
        .collect()
}

/// The first line of each test's first failure, `None` for a test without one.
pub fn first_messages(file: &FileReport) -> Vec<Option<String>> {
    file.tests
        .iter()
        .map(|test| {
            test.failures.first().map(|failure| {
                failure
                    .headline()
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
        })
        .collect()
}

/// The binary with an empty environment, no colour and one job, so the host (such as
/// `CI=true` on GitHub) cannot change its behaviour.
pub fn binary(cwd: &Path) -> assert_cmd::Command {
    let mut command = bare_binary(cwd);
    command.args(["--color", "never", "--jobs", "1"]);
    command
}

/// The binary with an empty environment and no arguments.
pub fn bare_binary(cwd: &Path) -> assert_cmd::Command {
    let mut command = assert_cmd::Command::cargo_bin("compact-test").unwrap();
    command.env_clear().current_dir(cwd);
    command
}
