//! No failure shape ends in a passed test, a passed file or exit code 0.

mod support;

use std::io::Read as _;
use std::process::{Command, Stdio};

use compact_test::{FileErrorKind, FileStatus, TestStatus};

use support::{file, first_messages, statuses};

fn s(text: &str) -> String {
    text.to_owned()
}

#[test]
fn a_thrown_value_of_any_kind_fails_its_test() {
    let report = support::run("thrown");
    let values = file(&report, "values.test.ts");
    let (last, thrown) = values.tests.split_last().unwrap();
    for (test, message) in thrown.iter().zip(first_messages(values)) {
        assert_eq!(test.status, TestStatus::Failed, "{test:?}");
        let message = message.unwrap_or_default();
        let text = message.split_once(": ").map_or("", |(_, text)| text);
        assert!(!text.is_empty(), "{}: {message:?}", test.title);
    }
    assert_eq!(last.status, TestStatus::Passed);
    assert_eq!(values.status(), FileStatus::Failed);
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn a_second_outcome_for_one_test_fails_the_file() {
    let report = support::run("forged");
    let forged = &report.files[0];
    assert!(
        forged
            .errors
            .iter()
            .any(|error| error.kind == FileErrorKind::Engine),
        "{:?}",
        forged.errors
    );
    assert_eq!(forged.status(), FileStatus::Failed);
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn registering_a_test_while_tests_run_throws() {
    let report = support::run("late");
    let late = &report.files[0];
    assert_eq!(
        statuses(late),
        [
            (s("registers a test while running"), TestStatus::Failed),
            (s("registers a describe while running"), TestStatus::Failed),
            (s("registers a hook while running"), TestStatus::Failed),
            (s("passes after them"), TestStatus::Passed),
        ]
    );
    assert_eq!(
        first_messages(late)[..3],
        [
            Some(s(
                "Error: compact-test: it cannot be called while tests run"
            )),
            Some(s(
                "Error: compact-test: describe cannot be called while tests run"
            )),
            Some(s(
                "Error: compact-test: afterEach cannot be called while tests run"
            )),
        ]
    );
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn process_exit_in_a_test_fails_the_test() {
    let report = support::run("process-exit");
    let exit = &report.files[0];
    assert!(
        exit.tests
            .iter()
            .all(|test| test.status == TestStatus::Failed),
        "{:?}",
        exit.tests
    );
    assert_eq!(exit.tests.len(), 5);
    support::binary(&support::fixture("process-exit"))
        .assert()
        .code(1);
}

#[test]
fn a_closed_stdout_does_not_change_the_exit_code() {
    let mut child = Command::new(assert_cmd::cargo::cargo_bin("compact-test"))
        .args(["--color", "never", "--jobs", "1"])
        .current_dir(support::fixture("basic"))
        .env_clear()
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(1), "{stderr}");
}

#[test]
fn a_tracked_assertion_failing_late_fails_its_test() {
    let report = support::run("tracked");
    let late = &report.files[0];
    assert_eq!(late.tests[0].status, TestStatus::Failed);
    assert_eq!(
        first_messages(late)[0].as_deref(),
        Some("Error: expected [Function] to throw error including 'nope' but got 'boom'")
    );
    assert_eq!(late.tests[1].status, TestStatus::Passed);
}

#[test]
fn an_unawaited_assertion_at_the_top_level_fails_its_file() {
    let report = support::run("loose");
    let loose = &report.files[0];
    assert_eq!(loose.tests[0].status, TestStatus::Passed);
    assert_eq!(loose.unhandled.len(), 1, "{:?}", loose.unhandled);
    assert_eq!(loose.status(), FileStatus::Failed);
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn an_unsupported_api_throws_naming_it() {
    let report = support::run("unsupported");
    let names = &report.files[0];
    for (test, message) in names.tests.iter().zip(first_messages(names)) {
        assert_eq!(test.status, TestStatus::Failed, "{test:?}");
        let message = message.unwrap_or_default();
        let api = test.title.rsplit('.').next().unwrap();
        assert!(message.contains(api), "{}: {message}", test.title);
        assert!(
            message.contains("not supported"),
            "{}: {message}",
            test.title
        );
    }
    assert_eq!(names.tests.len(), 6);
}
