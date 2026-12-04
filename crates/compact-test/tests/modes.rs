//! Modifiers, `.only`, the CI rule, the name pattern and `each` titles.

mod support;

use compact_test::{FileErrorKind, RunReport, TestStatus};

use support::{file, first_messages, statuses};

fn s(text: &str) -> String {
    text.to_owned()
}

#[test]
fn a_skipped_test_never_runs_and_is_never_passed() {
    let report = support::run("lifecycle");
    let modifiers = file(&report, "modifiers.test.ts");
    assert_eq!(
        statuses(modifiers),
        [
            (s("modifiers > runs"), TestStatus::Passed),
            (s("modifiers > skip"), TestStatus::Skipped),
            (s("modifiers > skipIf true"), TestStatus::Skipped),
            (s("modifiers > skipIf false"), TestStatus::Passed),
            (s("modifiers > runIf false"), TestStatus::Skipped),
            (s("modifiers > runIf true"), TestStatus::Passed),
            (s("modifiers > todo"), TestStatus::Todo),
            (s("modifiers > test is it"), TestStatus::Passed),
            (s("describe.skip > inside"), TestStatus::Skipped),
            (s("describe.skipIf true > inside"), TestStatus::Skipped),
            (s("describe.runIf false > inside"), TestStatus::Skipped),
            (s("describe.todo > is todo"), TestStatus::Todo),
        ]
    );
    assert!(modifiers.errors.is_empty(), "{:?}", modifiers.errors);
    assert_eq!(report.exit_code(false), 0);
}

#[test]
fn an_option_other_than_timeout_fails_the_file_at_load() {
    let report = support::run("options");
    let refused = [
        ("describe-skip.test.ts", "skip"),
        ("each-retry.test.ts", "retry"),
        ("fails.test.ts", "fails"),
        ("inherited.test.ts", "fails"),
        ("only-repeats.test.ts", "repeats"),
    ];
    for (relative, key) in refused {
        let message = format!("Error: compact-test: test option '{key}' is not supported");
        assert_eq!(load_errors(&report, relative), [message], "{relative}");
    }
    assert_eq!(
        statuses(file(&report, "timeout.test.ts")),
        [
            (s("timeouts > takes an options object"), TestStatus::Passed),
            (s("timeouts > takes a timeout last"), TestStatus::Passed),
        ]
    );
}

#[test]
fn options_after_the_function_fail_the_file_at_load() {
    let report = support::run("options");
    let message = "TypeError: compact-test: it(name, fn, options) is not supported; \
                   pass options as the second argument";
    assert_eq!(load_errors(&report, "options-last.test.ts"), [message]);
}

/// The headlines of a file that failed to load and reported no test.
fn load_errors(report: &RunReport, relative: &str) -> Vec<String> {
    let refused = file(report, relative);
    assert!(refused.tests.is_empty(), "{relative}: {:?}", refused.tests);
    refused
        .errors
        .iter()
        .map(|error| {
            assert_eq!(error.kind, FileErrorKind::Load, "{relative}");
            error.failure.headline()
        })
        .collect()
}

#[test]
fn only_limits_its_own_file() {
    let report = support::run("only");
    assert_eq!(
        statuses(file(&report, "a-only.test.ts")),
        [
            (s("file with only > focused"), TestStatus::Passed),
            (s("file with only > unfocused"), TestStatus::Skipped),
        ]
    );
    assert_eq!(
        statuses(file(&report, "b-other.test.ts")),
        [(s("runs in full"), TestStatus::Passed)]
    );
    assert_eq!(report.exit_code(false), 0);
}

#[test]
fn with_ci_set_an_only_test_fails() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("only", temp.path());
    options.ci = true;
    let report = support::run_with(&options);
    let only = file(&report, "a-only.test.ts");
    assert_eq!(only.tests[0].status, TestStatus::Failed);
    assert_eq!(
        first_messages(only)[0].as_deref(),
        Some("Error: [compact-test] Unexpected .only modifier. Remove it")
    );
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn the_name_pattern_matches_the_arrow_joined_name() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("filter", temp.path());
    options.test_name_pattern = Some("outer > inner > leaf one".to_owned());
    let report = support::run_with(&options);
    assert_eq!(
        statuses(&report.files[0]),
        [
            (s("outer > inner > leaf one"), TestStatus::Passed),
            (s("outer > inner > leaf two"), TestStatus::Skipped),
        ]
    );
    assert_eq!(report.exit_code(false), 0);
}

#[test]
fn a_name_pattern_matching_no_test_exits_one() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("filter", temp.path());
    options.test_name_pattern = Some("inner leaf one".to_owned());
    let report = support::run_with(&options);
    assert!(
        report.files[0]
            .tests
            .iter()
            .all(|test| test.status == TestStatus::Skipped)
    );
    assert_eq!(report.exit_code(false), 1);
    assert_eq!(report.exit_code(true), 0);
}

#[test]
fn an_invalid_name_pattern_runs_no_spec_code() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("filter", temp.path());
    options.test_name_pattern = Some("(".to_owned());
    let report = support::run_with(&options);
    let names = &report.files[0];
    assert!(names.tests.is_empty());
    assert_eq!(names.errors[0].kind, FileErrorKind::Load);
    assert!(
        names.errors[0].failure.message.contains("/(/"),
        "{:?}",
        names.errors[0].failure
    );
    assert!(names.console.is_empty(), "{:?}", names.console);
}

#[test]
fn each_titles_render_as_vitest_renders_them() {
    let report = support::run("each");
    let titles = file(&report, "titles.test.ts");
    let names: Vec<String> = titles
        .tests
        .iter()
        .map(compact_test::TestReport::full_name)
        .collect();
    let expected = [
        "each > a",
        "each > -0",
        "each > NaN",
        "each > 1n",
        "each > { a: 1 }",
        "each > K { v: 1 }",
        "each > 1,2",
        "each > null",
        "each > undefined",
        "each > true",
        "each > d 1 i 1",
        "each > d 2.5 i 2",
        "each > d 0 i 0",
        "each > d 1n i 1n",
        "each > d NaN i NaN",
        "each > d 0 i NaN",
        "each > d 1 i NaN",
        "each > f 1",
        "each > f 2.5",
        "each > f -0",
        "each > f 1",
        "each > f NaN",
        "each > j {\"a\":1}",
        "each > o 'str'",
        "each > o 1",
        "each > 0 1 x",
        "each > 1 2 y",
        "each > 100% ok",
        "each > L 5n { x: 'D' } [ 1, 'a' ] D undefined undefined",
        "each > 1 + 2",
        "each > 3 + 4",
        "each > only one undefined",
        "suite A > in A",
    ];
    assert_eq!(names, expected);
    assert!(
        titles
            .tests
            .iter()
            .all(|test| test.status == TestStatus::Passed),
        "{:?}",
        titles.tests
    );
}

#[test]
fn a_json_title_with_a_bigint_fails_the_load() {
    let report = support::run("each-bigint");
    let json = &report.files[0];
    assert!(json.tests.is_empty());
    assert_eq!(json.errors[0].kind, FileErrorKind::Load);
    assert!(
        json.errors[0].failure.message.contains("BigInt"),
        "{:?}",
        json.errors[0].failure
    );
}
