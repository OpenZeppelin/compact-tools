//! `vi.fn`, `vi.mock` and the call matchers.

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
            "TypeError: compact-test: vi.spyOn is not supported (supported: vi.fn, vi.hoisted, vi.mock, vi.clearAllMocks)",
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
