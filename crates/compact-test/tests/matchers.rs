//! The matchers against vitest's recorded verdicts, and a smoke run with diffs.

mod support;

use compact_test::TestStatus;

use support::recorded::{Case, Difference, pinned};
use support::{file, first_messages};

#[test]
fn every_recorded_matcher_case_has_the_vitest_status() {
    Case {
        group: "matchers",
        name: "matchers",
        filter: "matchers.test.ts",
        configure: pinned,
        differences: &[],
    }
    .check();
}

#[test]
fn equality_and_to_throw_judge_structures_as_vitest_recorded() {
    Case {
        group: "matchers",
        name: "shapes",
        filter: "shapes.test.ts",
        configure: pinned,
        differences: &[],
    }
    .check();
}

#[test]
fn resolves_and_rejects_take_promises_as_vitest_recorded() {
    Case {
        group: "matchers",
        name: "settle",
        filter: "settle.test.ts",
        configure: pinned,
        differences: &[],
    }
    .check();
}

#[test]
fn argument_kinds_and_not_forms_fail_as_vitest_recorded() {
    Case {
        group: "matchers",
        name: "kinds",
        filter: "kinds.test.ts",
        configure: pinned,
        // A wrong argument kind throws, where vitest passes these three.
        differences: &[
            Difference::Test {
                name: "argument kinds > toMatch number expected",
                status: TestStatus::Failed,
                message: Some("TypeError: compact-test: toMatch expects a string or a RegExp, got 5"),
            },
            Difference::Test {
                name: "argument kinds > toHaveLength string expected",
                status: TestStatus::Failed,
                message: Some("TypeError: compact-test: toHaveLength expects a number, got '1'"),
            },
            Difference::Test {
                name: "argument kinds > toHaveProperty number path",
                status: TestStatus::Failed,
                message: Some(
                    "TypeError: compact-test: toHaveProperty expects a string or an array path, got 1",
                ),
            },
        ],
    }
    .check();
}

#[test]
fn the_matchers_pass_and_fail_as_vitest_recorded() {
    let report = support::run("matchers");
    let smoke = file(&report, "smoke.test.ts");
    let passes: Vec<_> = smoke
        .tests
        .iter()
        .filter(|test| test.ancestors == ["passes"])
        .collect();
    for test in &passes {
        assert_eq!(test.status, TestStatus::Passed, "{test:?}");
    }
    assert_eq!(passes.len(), 4);

    let fails: Vec<(String, String)> = smoke
        .tests
        .iter()
        .zip(first_messages(smoke))
        .filter(|(test, _)| test.ancestors == ["fails"])
        .map(|(test, message)| {
            assert_eq!(test.status, TestStatus::Failed, "{test:?}");
            (test.title.clone(), message.unwrap_or_default())
        })
        .collect();
    let expected: Vec<(String, String)> = smoke_failures()
        .iter()
        .map(|(title, message)| ((*title).to_owned(), (*message).to_owned()))
        .collect();
    assert_eq!(fails, expected);

    let diff = smoke
        .tests
        .iter()
        .find(|test| test.title == "toEqual shows a diff")
        .and_then(|test| test.failures[0].diff.clone())
        .unwrap();
    assert_eq!(
        diff,
        "- Expected\n+ Received\n\n  Object {\n-   \"a\": 2,\n+   \"a\": 1,\n  }"
    );
}

/// The smoke file's failing tests, in order, with their first message line.
fn smoke_failures() -> [(&'static str, &'static str); 16] {
    [
        (
            "toBe 0 -0",
            "AssertionError: expected +0 to be -0 // Object.is equality",
        ),
        (
            "toEqual Uint8Array vs Buffer",
            "AssertionError: expected Uint8Array[ 1, 2 ] to deeply equal Buffer[ 1, 2 ]",
        ),
        (
            "toStrictEqual class A vs class B",
            "AssertionError: expected A{ x: 1 } to strictly equal B{ x: 1 }",
        ),
        (
            "toThrow string mismatch",
            "AssertionError: expected [Function boom] to throw error including 'nope' but got 'boom xyz'",
        ),
        (
            "rejects on a resolved promise",
            "Error: promise resolved \"7\" instead of rejecting",
        ),
        (
            "rejects not awaited",
            "Error: Promise returned by `expect(actual).rejects.toThrow(expected)` was not awaited. This assertion is asynchronous and must be awaited; otherwise, it is not guaranteed to complete before the test finishes:",
        ),
        (
            "toHaveProperty on null",
            "TypeError: .toHaveProperty() expects to receive a valid object, but got null",
        ),
        (
            "toMatch on a number",
            "TypeError: .toMatch() expects to receive a string, but got number",
        ),
        (
            "expect with a message",
            "AssertionError: custom message: expected 1 to be 2 // Object.is equality",
        ),
        (
            "an unknown matcher",
            "TypeError: compact-test: expect(...).toBeFoo is not supported",
        ),
        (
            "an unknown expect property",
            "TypeError: compact-test: expect.objectContaining is not supported",
        ),
        (
            "not.toThrow on a non-function",
            "AssertionError: expected 5 to be a function",
        ),
        (
            "not.not.toBe on an equal value",
            "TypeError: compact-test: .not.not is not supported",
        ),
        (
            "not.not.toBe on a different value",
            "TypeError: compact-test: .not.not is not supported",
        ),
        (
            "a self cycle against a two-node cycle",
            "AssertionError: expected { next: [Circular] } to deeply equal { next: { next: [Circular] } }",
        ),
        (
            "toEqual shows a diff",
            "AssertionError: expected { a: 1 } to deeply equal { a: 2 }",
        ),
    ]
}
