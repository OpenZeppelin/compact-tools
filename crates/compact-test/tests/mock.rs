//! `vi.fn`, `vi.spyOn`, `vi.mock` and the call matchers.

mod support;

#[test]
fn a_lazily_imported_mock_behaves_as_vitest_recorded() {
    support::recorded::Case {
        group: "mock",
        name: "lazy",
        filter: "lazy.test.ts",
        configure: support::recorded::pinned,
        differences: &[],
    }
    .check();
}

#[test]
fn to_have_been_called_behaves_as_vitest_recorded() {
    support::recorded::Case {
        group: "mock",
        name: "called",
        filter: "called.test.ts",
        configure: support::recorded::pinned,
        differences: &[],
    }
    .check();
}

use compact_test::{FileErrorKind, TestStatus};

use support::{file, first_messages, statuses};

#[test]
fn a_lazily_imported_mock_of_an_uninstalled_package_works() {
    let temp = tempfile::tempdir().unwrap();
    let report = support::run_with(&support::options("mock", temp.path()));
    let lazy = file(&report, "lazy.test.ts");
    let passed: Vec<(String, TestStatus)> = statuses(lazy)
        .into_iter()
        .filter(|(name, _)| !name.starts_with("fails > "))
        .collect();
    assert!(
        passed
            .iter()
            .all(|(_, status)| *status == TestStatus::Passed),
        "{:?}",
        lazy.tests
    );
    assert_eq!(passed.len(), 4);
    let failed: Vec<String> = lazy
        .tests
        .iter()
        .zip(first_messages(lazy))
        .filter(|(test, _)| test.ancestors == ["fails"])
        .map(|(_, message)| message.unwrap_or_default())
        .collect();
    assert_eq!(
        failed,
        [
            "TypeError: [Function] is not a spy or a call to a spy!",
            "TypeError: compact-test: vi.useFakeTimers is not supported (supported: vi.fn, vi.spyOn, vi.hoisted, vi.mock, vi.clearAllMocks, vi.restoreAllMocks)",
            "Error: compact-test: mockReturnValue is not supported",
            "TypeError: compact-test: vi.mock supports bare package specifiers only; got './src/uses-fake.ts'",
            "Error: compact-test: 'fake-pkg' was imported by src/uses-fake.ts before vi.mock('fake-pkg') ran; compact-test does not hoist vi.mock. Import the code under test with a dynamic import() after vi.mock",
        ]
    );
    assert_eq!(
        std::fs::read_dir(temp.path()).unwrap().count(),
        0,
        "the facade directory outlived its file"
    );
}

#[test]
fn mocking_an_imported_package_throws_naming_the_importer() {
    let report = support::run("mock-static");
    let refused = &report.files[0];
    assert!(refused.tests.is_empty());
    assert_eq!(refused.errors[0].kind, FileErrorKind::Load);
    assert_eq!(
        refused.errors[0].failure.headline(),
        "Error: compact-test: '#fake' was imported by src/reads-fake.ts before vi.mock('#fake') ran; compact-test does not hoist vi.mock. Import the code under test with a dynamic import() after vi.mock"
    );
}

#[test]
fn spy_behaviour_matches_vitest() {
    support::recorded::Case {
        group: "mock",
        name: "spy",
        filter: "spy.test.ts",
        configure: support::recorded::pinned,
        differences: &[],
    }
    .check();
}

#[test]
fn spy_construction_naming_restore_and_clear_match_vitest() {
    support::recorded::Case {
        group: "mock",
        name: "spy-edges",
        filter: "spy-edges.test.ts",
        configure: support::recorded::pinned,
        differences: &[],
    }
    .check();
}

#[test]
fn spy_namespace_and_fetch_match_vitest() {
    support::recorded::Case {
        group: "mock",
        name: "spy-namespace",
        filter: "spy-namespace.test.ts",
        configure: support::recorded::pinned,
        differences: &[support::recorded::Difference::Test {
            name: "a spy on a module namespace export",
            status: TestStatus::Failed,
            message: Some("TypeError: Cannot redefine property: double"),
        }],
    }
    .check();
}

#[test]
fn a_spy_on_an_absent_global_is_removed_by_restore() {
    let report = support::run("spy");
    let spy = file(&report, "spy.test.ts");
    assert_eq!(spy.tests.len(), 6, "{:?}", spy.tests);
    for (name, status) in statuses(spy) {
        assert_eq!(status, TestStatus::Passed, "{name}: {:?}", spy.tests);
    }
}

/// The names `vi.spyOn(globalThis, name)` accepts with no property there, read from the
/// runner's own source.
fn absent_web_globals() -> Vec<&'static str> {
    let source = include_str!("../src/js/vi.js");
    let list = source
        .split_once("const ABSENT_WEB_GLOBALS = [")
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(list, _)| list)
        .expect("vi.js declares ABSENT_WEB_GLOBALS");
    list.split('\'').skip(1).step_by(2).collect()
}

#[test]
fn the_absent_globals_list_names_only_absent_globals() {
    let names = absent_web_globals();
    assert!(!names.is_empty());
    let root = tempfile::tempdir().unwrap();
    // An empty compact.toml stops config discovery at the temp root.
    std::fs::write(root.path().join("compact.toml"), "").unwrap();
    let mut checks = String::new();
    for name in &names {
        checks.push_str("  expect('");
        checks.push_str(name);
        checks.push_str("' in globalThis).toBe(false);\n");
    }
    std::fs::write(
        root.path().join("absent.test.ts"),
        format!("import {{ expect, it }} from 'vitest';\n\nit('absent', () => {{\n{checks}}});\n"),
    )
    .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let options = compact_test::RunOptions::new(root.path(), root.path(), temp.path());
    let report = compact_test::run(&options, &mut ()).unwrap();
    assert_eq!(
        statuses(&report.files[0]),
        [("absent".to_owned(), TestStatus::Passed)],
        "{:?}",
        report.files[0]
    );
}
