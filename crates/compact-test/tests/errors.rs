//! Uncaught exceptions and unhandled rejections: listed on their file, which fails, while
//! every test keeps its own status.

mod support;

use compact_test::{FileStatus, TestStatus, UnhandledKind};

use support::file;
use support::recorded::{Case, pinned};

fn recorded(name: &'static str, filter: &'static str) -> Case<'static> {
    Case {
        group: "errors",
        name,
        filter,
        configure: pinned,
        differences: &[],
    }
}

#[test]
fn timers_and_floating_rejections_count_as_vitest_recorded() {
    recorded("timer", "timer.test.ts").check();
    recorded("last", "last.test.ts").check();
    recorded("top-level", "top-level.test.ts").check();
}

#[test]
fn load_failures_report_no_tests_as_vitest_recorded() {
    recorded("load-throw", "load-throw.test.ts").check();
    recorded("missing-import", "missing-import.test.ts").check();
    recorded("bigint-title", "bigint-title.test.ts").check();
}

#[test]
fn an_empty_file_and_an_empty_describe_fail_as_vitest_recorded() {
    recorded("empty", "empty.test.ts").check();
    recorded("no-tests-describe", "no-tests-describe.test.ts").check();
}

#[test]
fn unawaited_and_late_rejections_count_as_vitest_recorded() {
    recorded("unawaited-rejects", "unawaited-rejects.test.ts").check();
    recorded("late-rejection", "late-rejection.test.ts").check();
}

fn unhandled(report: &compact_test::FileReport) -> Vec<(UnhandledKind, String, Option<String>)> {
    report
        .unhandled
        .iter()
        .map(|error| (error.kind, error.failure.headline(), error.test.clone()))
        .collect()
}

#[test]
fn a_timer_that_throws_in_a_passing_test_fails_the_run() {
    let report = support::run("errors");
    let timer = file(&report, "timer.test.ts");
    assert!(
        timer
            .tests
            .iter()
            .all(|test| test.status == TestStatus::Passed),
        "{:?}",
        timer.tests
    );
    assert_eq!(
        unhandled(timer),
        [
            (
                UnhandledKind::Exception,
                "Error: timer boom".to_owned(),
                Some("passes while a timer throws".to_owned())
            ),
            (
                UnhandledKind::Rejection,
                "Error: floating".to_owned(),
                Some("leaves a rejection floating".to_owned())
            ),
        ]
    );
    assert_eq!(timer.status(), FileStatus::Failed);
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn an_unhandled_rejection_in_the_last_test_is_reported() {
    let report = support::run("errors");
    let last = file(&report, "last.test.ts");
    assert_eq!(last.tests[0].status, TestStatus::Passed);
    assert_eq!(
        unhandled(last),
        [(
            UnhandledKind::Rejection,
            "Error: late".to_owned(),
            Some("leaves a rejection floating as the last test".to_owned())
        )]
    );
}

#[test]
fn a_top_level_rejection_is_reported_and_the_tests_still_run() {
    let report = support::run("errors");
    let top = file(&report, "top-level.test.ts");
    assert_eq!(top.tests[0].status, TestStatus::Passed);
    assert_eq!(
        unhandled(top),
        [(
            UnhandledKind::Rejection,
            "Error: top-level rejection".to_owned(),
            None
        )]
    );
    assert!(top.errors.is_empty(), "{:?}", top.errors);
}

#[test]
fn work_already_due_when_the_last_hook_ends_fails_its_file() {
    let report = support::run("pending");
    let due: Vec<_> = report
        .files
        .iter()
        .filter(|file| file.relative != "far-timer.test.ts")
        .collect();
    assert_eq!(due.len(), 13);
    for file in due {
        let label = &file.relative;
        assert_eq!(file.status(), FileStatus::Failed, "{label}");
        assert_eq!(file.unhandled.len(), 1, "{label}: {:?}", file.unhandled);
    }
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn an_unawaited_assertion_made_by_due_work_fails_its_file() {
    let report = support::run("late-assertion");
    assert_eq!(report.files.len(), 2);
    for file in &report.files {
        assert_eq!(file.status(), FileStatus::Failed, "{}", file.relative);
    }
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn an_unawaited_assertion_outside_any_test_that_never_settles_names_itself() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("late-never", temp.path());
    options.hook_timeout = Some(50);
    let report = support::run_with(&options);
    let never = &report.files[0];
    assert_eq!(never.tests[0].status, TestStatus::Passed);
    let message = "Error: compact-test: an unawaited assertion made outside any test \
                   or hook did not settle in 50ms";
    assert_eq!(
        unhandled(never),
        [(UnhandledKind::Rejection, message.to_owned(), None)]
    );
    assert_eq!(never.status(), FileStatus::Failed);
}

#[test]
fn a_timer_whose_delay_has_not_passed_when_the_file_ends_is_dropped() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("pending", temp.path());
    options.filters = vec!["far-timer".to_owned()];
    let report = support::run_with(&options);
    let far = file(&report, "far-timer.test.ts");
    assert_eq!(far.status(), FileStatus::Passed);
    assert!(far.unhandled.is_empty(), "{:?}", far.unhandled);
    assert_eq!(report.exit_code(false), 0);
}

#[test]
fn the_binary_lists_unhandled_errors_and_exits_one() {
    let output = support::binary(&support::fixture("errors"))
        .arg("timer")
        .assert()
        .code(1)
        .get_output()
        .clone();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Unhandled Errors 2"), "{stdout}");
    assert!(
        stdout.contains("Uncaught Exception: Error: timer boom"),
        "{stdout}"
    );
    assert!(
        stdout.contains("This error was raised during \"passes while a timer throws\"."),
        "{stdout}"
    );
    assert!(stdout.contains("     Errors  2 errors"), "{stdout}");
}
