//! Running spec files: statuses, load failures, hooks and exit codes.

mod support;

use compact_test::{FileErrorKind, FileStatus, TestStatus};

use support::{file, first_messages, statuses};

fn s(text: &str) -> String {
    text.to_owned()
}

#[test]
fn a_failing_assertion_fails_its_test_and_its_file() {
    let report = support::run("basic");
    let failing = file(&report, "failing.test.ts");
    assert_eq!(
        statuses(failing),
        [
            (s("failing > fails a matcher"), TestStatus::Failed),
            (s("failing > fails an async body"), TestStatus::Failed),
            (s("failing > still runs after failures"), TestStatus::Passed),
        ]
    );
    assert_eq!(
        first_messages(failing),
        [
            Some(s(
                "AssertionError: expected 1 to be 2 // Object.is equality"
            )),
            Some(s("Error: async boom")),
            None,
        ]
    );
    assert_eq!(failing.status(), FileStatus::Failed);
    let stack = failing.tests[0].failures[0].stack.as_deref().unwrap();
    assert_eq!(stack.lines().next(), Some("at failing.test.ts:5:15"));

    let passing = file(&report, "passing.test.ts");
    assert_eq!(passing.status(), FileStatus::Passed);
    assert_eq!(passing.tests.len(), 2);
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn a_spec_that_throws_at_top_level_reports_no_tests_and_fails() {
    let report = support::run("load");
    let thrown = file(&report, "top-level-throw.test.ts");
    assert!(thrown.tests.is_empty());
    assert_eq!(thrown.errors.len(), 1);
    assert_eq!(thrown.errors[0].kind, FileErrorKind::Load);
    assert_eq!(thrown.errors[0].failure.headline(), "TypeError: load");
    assert_eq!(thrown.status(), FileStatus::Failed);

    let missing = file(&report, "missing-import.test.ts");
    assert!(missing.tests.is_empty());
    assert_eq!(missing.errors[0].kind, FileErrorKind::Load);
    assert!(
        missing.errors[0].failure.message.contains("not-there.ts"),
        "{:?}",
        missing.errors[0].failure
    );
}

#[test]
fn hooks_run_in_vitest_order() {
    let report = support::run("hooks");
    let order = file(&report, "order.test.ts");
    assert!(
        order
            .tests
            .iter()
            .all(|test| test.status == TestStatus::Passed),
        "{:?}",
        order.tests
    );
    assert_eq!(order.status(), FileStatus::Passed);
}

#[test]
fn a_failing_hook_fails_or_skips_as_vitest_does() {
    let report = support::run("hooks");
    let throws = file(&report, "throws.test.ts");
    assert_eq!(
        statuses(throws),
        [
            (s("beforeAll throws > is skipped"), TestStatus::Skipped),
            (s("beforeAll throws > is skipped too"), TestStatus::Skipped),
            (
                s("beforeEach throws > fails with the hook error"),
                TestStatus::Failed
            ),
            (
                s("afterEach throws > fails a passing body"),
                TestStatus::Failed
            ),
            (
                s("afterEach throws > keeps its own error first"),
                TestStatus::Failed
            ),
            (
                s("after the others > saw the afterAll of the failed beforeAll scope"),
                TestStatus::Passed
            ),
        ]
    );
    let messages = first_messages(throws);
    assert_eq!(messages[2].as_deref(), Some("Error: beforeEach boom"));
    assert_eq!(messages[3].as_deref(), Some("Error: afterEach boom"));
    assert_eq!(messages[4].as_deref(), Some("Error: own boom"));
    assert_eq!(throws.errors.len(), 1);
    assert_eq!(throws.errors[0].kind, FileErrorKind::Suite);
    assert_eq!(throws.errors[0].suite, ["beforeAll throws"]);
}

#[test]
fn a_failing_after_all_and_an_empty_describe_fail_the_file() {
    let report = support::run("hooks");
    let suite_errors = file(&report, "suite-errors.test.ts");
    assert_eq!(
        statuses(suite_errors),
        [(s("afterAll throws > keeps its status"), TestStatus::Passed)]
    );
    let errors: Vec<(Vec<String>, String)> = suite_errors
        .errors
        .iter()
        .map(|error| (error.suite.clone(), error.failure.headline()))
        .collect();
    assert_eq!(
        errors,
        [
            (vec![s("afterAll throws")], s("Error: afterAll boom")),
            (vec![s("empty")], s("Error: No test found in suite empty")),
        ]
    );
    assert_eq!(suite_errors.status(), FileStatus::Failed);
}

#[test]
fn hooks_of_a_skipped_describe_never_run() {
    let report = support::run("skipped-hooks");
    let skipped = &report.files[0];
    assert_eq!(
        statuses(skipped),
        [
            (s("skipped suite > never runs"), TestStatus::Skipped),
            (s("passes"), TestStatus::Passed),
        ]
    );
    assert!(skipped.errors.is_empty(), "{:?}", skipped.errors);
    assert_eq!(report.exit_code(false), 0);
}

#[test]
fn an_async_describe_fails_its_file() {
    let report = support::run("async-describe");
    let late = &report.files[0];
    let errors: Vec<(Vec<String>, String)> = late
        .errors
        .iter()
        .map(|error| (error.suite.clone(), error.failure.headline()))
        .collect();
    let returned = "Error: compact-test: describe('async suite') returned a promise; \
                    describe callbacks must be synchronous";
    assert_eq!(
        errors,
        [
            (vec![s("async suite")], s(returned)),
            (
                vec![s("async suite")],
                s("Error: No test found in suite async suite")
            ),
        ]
    );
    assert_eq!(late.status(), FileStatus::Failed);
}

#[test]
fn a_throwing_cleanup_from_before_all_fails_the_file() {
    let report = support::run("cleanup");
    let cleanup = &report.files[0];
    assert_eq!(cleanup.tests[0].status, TestStatus::Passed);
    let errors: Vec<(FileErrorKind, Vec<String>, String)> = cleanup
        .errors
        .iter()
        .map(|error| (error.kind, error.suite.clone(), error.failure.headline()))
        .collect();
    assert_eq!(
        errors,
        [(
            FileErrorKind::Suite,
            vec![s("suite")],
            s("Error: cleanup of beforeAll failed")
        )]
    );
    assert_eq!(cleanup.status(), FileStatus::Failed);
}

#[test]
fn an_empty_spec_file_fails() {
    let report = support::run("empty");
    let nothing = file(&report, "nothing.test.ts");
    assert!(nothing.tests.is_empty());
    assert_eq!(
        nothing.errors[0].failure.headline(),
        "Error: No test suite found in file nothing.test.ts"
    );
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn a_compiled_contract_spec_runs_without_yarn() {
    let install = support::fixture("../../../compact-engine/tests/fixtures/pin-0.21/node_modules");
    assert!(
        install.is_dir(),
        "run `npm ci --ignore-scripts --prefix crates/compact-engine/tests/fixtures/pin-0.21` first"
    );
    let report = support::run("contract");
    let counter = file(&report, "counter.test.ts");
    assert_eq!(
        statuses(counter),
        [(s("Counter > increments n once"), TestStatus::Passed)],
        "{counter:?}"
    );
}

#[test]
fn the_binary_exits_zero_when_every_file_passes_and_one_otherwise() {
    support::binary(&support::fixture("basic"))
        .arg("passing")
        .assert()
        .code(0);
    support::binary(&support::fixture("basic")).assert().code(1);
    support::binary(&support::fixture("basic"))
        .arg("no-such-file")
        .assert()
        .code(1);
}

#[test]
fn a_frame_in_a_library_builtin_stays_in_the_stack() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("builtin-frames", temp.path());
    options.builtins = vec![(
        "lib-under-test".to_owned(),
        "export function boom() {\n  throw new Error('boom');\n}\n".into(),
    )];
    let report = support::run_with(&options);
    let stack = report.files[0].tests[0].failures[0]
        .stack
        .as_deref()
        .unwrap();
    assert_eq!(
        stack.lines().collect::<Vec<_>>(),
        [
            "at boom (engine:lib-under-test:2:9)",
            "at thrower.test.ts:5:3"
        ]
    );
}

#[test]
fn the_engine_script_frames_of_a_node_error_are_dropped() {
    let report = support::run("engine-frames");
    let stack = report.files[0].tests[0].failures[0]
        .stack
        .as_deref()
        .unwrap();
    assert_eq!(
        stack.lines().collect::<Vec<_>>(),
        ["at decode (helper.test.ts:4:17)", "at helper.test.ts:8:3"]
    );
}
