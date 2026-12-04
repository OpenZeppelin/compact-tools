//! Timeouts and the deadline that stops a file whose code never yields. No assertion
//! compares durations: bodies never settle or never yield.

mod support;

use std::time::Duration;

use compact_test::{FileErrorKind, TestStatus};

use support::{file, first_messages};

fn messages(report: &compact_test::FileReport) -> Vec<String> {
    first_messages(report)
        .into_iter()
        .map(Option::unwrap_or_default)
        .collect()
}

#[test]
fn the_most_specific_timeout_wins() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("timeouts", temp.path());
    options.test_timeout = Some(40);
    let report = support::run_with(&options);
    let timeouts = file(&report, "timeouts.test.ts");
    assert_eq!(
        messages(timeouts),
        [
            "TestTimeoutError: Test timed out in 40ms.",
            "TestTimeoutError: Test timed out in 50ms.",
            "",
            "TestTimeoutError: Test timed out in 60ms.",
            "TestTimeoutError: Test timed out in 70ms.",
            "TestTimeoutError: Test timed out in 80ms.",
            "HookTimeoutError: Hook timed out in 90ms.",
        ]
    );
    assert_eq!(timeouts.tests[2].status, TestStatus::Passed);
    assert!(timeouts.errors.is_empty(), "{:?}", timeouts.errors);
}

#[test]
fn a_test_api_timeout_out_of_range_is_refused() {
    let report = support::run("timeouts-invalid");
    let zero = &report.files[0];
    assert!(zero.tests.is_empty());
    assert_eq!(zero.errors[0].kind, FileErrorKind::Load);
    assert_eq!(
        zero.errors[0].failure.headline(),
        "TypeError: compact-test: the timeout of \"zero\" must be 1 to 2147483647 ms, got 0"
    );
}

#[test]
fn a_test_that_never_yields_stops_its_file_and_fails_the_rest() {
    let report = support::run("stop");
    let spin = &report.files[0];
    assert!(
        spin.tests
            .iter()
            .all(|test| test.status == TestStatus::Failed)
    );
    assert_eq!(
        spin.tests[0].failures[0].headline(),
        "TestTimeoutError: Test timed out in 50ms.\ncompact-test stopped the file: the test did not yield"
    );
    assert_eq!(
        messages(spin)[1..],
        [
            "Error: not run: the file was stopped after \"spins\" timed out",
            "Error: not run: the file was stopped after \"spins\" timed out",
        ]
    );
    assert_eq!(spin.errors.len(), 1);
    assert_eq!(spin.errors[0].kind, FileErrorKind::Stopped);
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn a_hook_that_never_yields_stops_its_file() {
    let report = support::run("stop-hook");
    let spin = &report.files[0];
    assert_eq!(spin.tests[0].status, TestStatus::Failed);
    assert_eq!(
        spin.errors[0].failure.message,
        "compact-test stopped the file: a hook or a callback between tests did not yield"
    );
    assert_eq!(spin.errors[0].kind, FileErrorKind::Stopped);
}

#[test]
fn a_spec_that_never_finishes_loading_is_stopped() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("stop-load", temp.path());
    options.collect_deadline = Duration::from_millis(200);
    let report = support::run_with(&options);
    let spin = &report.files[0];
    assert!(spin.tests.is_empty());
    assert_eq!(spin.errors[0].kind, FileErrorKind::Stopped);
    assert_eq!(
        spin.errors[0].failure.message,
        "compact-test stopped the file: loading the spec did not yield"
    );
}

#[test]
fn a_stubbed_clock_neither_trips_nor_hides_a_timeout() {
    let report = support::run("clock");
    let stubbed = &report.files[0];
    assert_eq!(
        messages(stubbed),
        ["TestTimeoutError: Test timed out in 50ms.", ""]
    );
    assert_eq!(stubbed.tests[1].status, TestStatus::Passed);
}

#[test]
fn a_top_level_await_that_never_settles_fails_the_load() {
    let report = support::run("tla");
    let never = &report.files[0];
    assert!(never.tests.is_empty());
    assert_eq!(never.errors.len(), 1);
    // The engine ends the load itself: no deadline is reached.
    assert_eq!(
        never.errors[0].kind,
        FileErrorKind::Engine,
        "{:?}",
        never.errors
    );
    assert_eq!(
        never.errors[0].failure.message,
        "Top-level await promise never resolved"
    );
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn every_hook_and_a_timer_between_tests_that_never_yield_stop_their_file() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("stop-hooks", temp.path());
    options.test_timeout = Some(50);
    options.hook_timeout = Some(50);
    options.jobs = std::num::NonZeroUsize::new(4).unwrap();
    let report = support::run_with(&options);
    assert_eq!(report.files.len(), 4);
    for stopped in &report.files {
        assert!(
            stopped
                .errors
                .iter()
                .any(|error| error.kind == FileErrorKind::Stopped),
            "{}: {:?}",
            stopped.relative,
            stopped.errors
        );
        assert_eq!(
            stopped.status(),
            compact_test::FileStatus::Failed,
            "{}",
            stopped.relative
        );
    }
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn work_that_never_yields_after_the_last_test_stops_its_file() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("stop-idle", temp.path());
    options.hook_timeout = Some(50);
    let report = support::run_with(&options);
    let idle = &report.files[0];
    assert_eq!(idle.tests[0].status, TestStatus::Passed);
    assert_eq!(idle.errors.len(), 1, "{:?}", idle.errors);
    assert_eq!(idle.errors[0].kind, FileErrorKind::Stopped);
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn a_spec_flooding_the_console_is_still_stopped() {
    let report = support::run("flood");
    let flood = &report.files[0];
    assert_eq!(flood.tests[0].status, TestStatus::Passed);
    assert_eq!(flood.tests[1].status, TestStatus::Failed);
    assert_eq!(flood.errors[0].kind, FileErrorKind::Stopped);
    let written: usize = flood.console.iter().map(|chunk| chunk.text.len()).sum();
    assert!(written >= 10_000_000, "{written}");
}

/// A temp directory holding one spec per `(name, source)`.
fn specs(sources: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (name, source) in sources {
        let body = format!("import {{ beforeEach, describe, it }} from 'vitest';\n{source}\n");
        std::fs::write(dir.path().join(format!("{name}.test.ts")), body).unwrap();
    }
    dir
}

#[test]
fn every_test_api_timeout_out_of_range_is_refused() {
    let dir = specs(&[
        ("negative", "it('t', () => {}, -1);"),
        ("infinite", "it('t', () => {}, Infinity);"),
        ("nan", "it('t', () => {}, NaN);"),
        ("string", "it('t', () => {}, '50' as never);"),
        ("too-large", "it('t', () => {}, 2 ** 31);"),
        (
            "describe",
            "describe('d', { timeout: 0 }, () => { it('t', () => {}); });",
        ),
        ("hook", "beforeEach(() => {}, 0);\nit('t', () => {});"),
    ]);
    let temp = tempfile::tempdir().unwrap();
    let options = compact_test::RunOptions::new(dir.path(), dir.path(), temp.path());
    let report = support::run_with(&options);
    assert_eq!(report.files.len(), 7);
    for refused in &report.files {
        assert!(refused.tests.is_empty(), "{}", refused.relative);
        assert_eq!(
            refused.errors[0].kind,
            FileErrorKind::Load,
            "{}",
            refused.relative
        );
        // A string is refused as a wrong argument kind, the rest for their range.
        let message = &refused.errors[0].failure.message;
        assert!(
            message.contains("must be 1 to 2147483647 ms")
                || message.contains("expects a timeout or an options object"),
            "{}: {:?}",
            refused.relative,
            refused.errors[0].failure
        );
    }
}

#[test]
fn every_load_that_never_finishes_is_stopped() {
    let dir = specs(&[
        ("describe-spin", "describe('d', () => { for (;;) {} });"),
        (
            "long-timer",
            "await new Promise((resolve) => setTimeout(resolve, 2 ** 31 - 1));",
        ),
    ]);
    let temp = tempfile::tempdir().unwrap();
    let mut options = compact_test::RunOptions::new(dir.path(), dir.path(), temp.path());
    options.collect_deadline = Duration::from_millis(200);
    let report = support::run_with(&options);
    assert_eq!(report.files.len(), 2);
    for stopped in &report.files {
        assert!(stopped.tests.is_empty(), "{}", stopped.relative);
        assert_eq!(
            stopped.errors[0].failure.message,
            "compact-test stopped the file: loading the spec did not yield",
            "{}",
            stopped.relative
        );
    }
}
