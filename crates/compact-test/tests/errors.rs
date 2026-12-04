//! Uncaught exceptions and unhandled rejections: listed on their file, which fails, while
//! every test keeps its own status.

mod support;

use compact_test::{FileStatus, TestStatus, UnhandledKind};

use support::file;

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
