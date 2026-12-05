//! Each file runs in its own runtime; a spec that patches globals or calls the runner's
//! internals fails loudly at worst; mock facades stay outside the project.

mod support;

use std::path::{Path, PathBuf};

use compact_test::{FileErrorKind, FileStatus, TestStatus};

use support::{file, first_messages, statuses};

fn s(text: &str) -> String {
    text.to_owned()
}

/// A test's status and first message line; `None` on a failure means any message.
type Verdict = (TestStatus, Option<String>);

/// Every path under `dir`, sorted, relative to it.
fn tree(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = walk(dir)
        .into_iter()
        .map(|path| path.strip_prefix(dir).unwrap().to_owned())
        .collect();
    paths.sort();
    paths
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            paths.extend(walk(&path));
        }
        paths.push(path);
    }
    paths
}

#[test]
fn a_file_sees_nothing_another_file_left() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("isolation", temp.path());
    let root = support::fixture("isolation").canonicalize().unwrap();
    options.env = vec![
        (s("KEPT"), s("yes")),
        (s("EXPECTED_CWD"), root.display().to_string()),
    ];
    let report = support::run_with(&options);
    for name in ["a-leaves.test.ts", "b-sees.test.ts"] {
        let checked = file(&report, name);
        assert_eq!(checked.tests[0].status, TestStatus::Passed, "{checked:?}");
        assert!(checked.unhandled.is_empty(), "{:?}", checked.unhandled);
    }
    assert_eq!(report.exit_code(false), 0);
}

#[test]
fn pending_timers_do_not_keep_a_file_running() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("isolation", temp.path());
    options.filters = vec![s("a-leaves")];
    let report = support::run_with(&options);
    assert_eq!(report.files[0].status(), FileStatus::Passed);
}

/// Each `sabotage` file with the verdicts its tests must keep.
fn sabotage_verdicts() -> [(&'static str, Vec<Verdict>); 8] {
    let timeout = s("TestTimeoutError: Test timed out in 50ms.");
    let fails = s("AssertionError: expected 1 to be 2 // Object.is equality");
    [
        (
            "promise.test.ts",
            vec![
                (TestStatus::Failed, Some(timeout.clone())),
                (TestStatus::Failed, Some(fails.clone())),
                (TestStatus::Passed, None),
            ],
        ),
        (
            "promise-statics.test.ts",
            vec![
                (TestStatus::Failed, Some(timeout.clone())),
                (TestStatus::Failed, Some(s("Error: boom"))),
                (
                    TestStatus::Failed,
                    Some(s("Error: expected 2 to be undefined // Object.is equality")),
                ),
                (TestStatus::Failed, None),
                (TestStatus::Passed, None),
            ],
        ),
        (
            "timers.test.ts",
            vec![
                (TestStatus::Failed, Some(timeout)),
                (TestStatus::Passed, None),
            ],
        ),
        (
            "helpers.test.ts",
            vec![
                (TestStatus::Failed, Some(fails.clone())),
                (
                    TestStatus::Failed,
                    Some(s(
                        "AssertionError: expected { a: 1 } to deeply equal { a: 2 }",
                    )),
                ),
                (TestStatus::Passed, None),
            ],
        ),
        (
            "symbol-for.test.ts",
            vec![
                (TestStatus::Failed, Some(fails.clone())),
                (TestStatus::Passed, None),
            ],
        ),
        (
            "internal.test.ts",
            vec![
                (TestStatus::Failed, None),
                (TestStatus::Failed, None),
                (TestStatus::Failed, Some(fails.clone())),
                (TestStatus::Passed, None),
            ],
        ),
        (
            "console.test.ts",
            vec![
                (TestStatus::Failed, Some(fails.clone())),
                (TestStatus::Passed, None),
            ],
        ),
        (
            "polyfill-first.test.ts",
            vec![(TestStatus::Failed, Some(fails))],
        ),
    ]
}

#[test]
fn patching_globals_never_turns_a_failure_into_a_pass() {
    let report = support::run("sabotage");
    for (name, expected) in sabotage_verdicts() {
        let patched = file(&report, name);
        let got: Vec<Verdict> = patched
            .tests
            .iter()
            .zip(first_messages(patched))
            .zip(&expected)
            .map(|((test, message), (_, want))| {
                // `None` in the table: any message, checked below.
                let message = if want.is_none() && test.status == TestStatus::Failed {
                    None
                } else {
                    message
                };
                (test.status, message)
            })
            .collect();
        assert_eq!(got, expected, "{name}");
        assert_eq!(patched.status(), FileStatus::Failed, "{name}");
    }
    let internal = file(&report, "internal.test.ts");
    for message in &first_messages(internal)[..2] {
        assert!(
            message
                .as_deref()
                .unwrap_or_default()
                .starts_with("TypeError: "),
            "{message:?}"
        );
    }
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn mock_facades_are_removed_however_the_file_ends() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("facades", temp.path());
    options.jobs = std::num::NonZeroUsize::new(4).unwrap();
    let before = tree(&support::fixture("facades"));
    let report = support::run_with(&options);
    assert_eq!(
        report
            .files
            .iter()
            .map(|file| (file.relative.as_str(), file.status()))
            .collect::<Vec<_>>(),
        [
            ("a-passed.test.ts", FileStatus::Passed),
            ("b-failed.test.ts", FileStatus::Failed),
            ("c-load.test.ts", FileStatus::Failed),
            ("d-stopped.test.ts", FileStatus::Failed),
        ]
    );
    assert_eq!(
        file(&report, "c-load.test.ts").errors[0].kind,
        FileErrorKind::Load
    );
    assert_eq!(
        file(&report, "d-stopped.test.ts").errors[0].kind,
        FileErrorKind::Stopped
    );
    assert_eq!(tree(temp.path()), Vec::<PathBuf>::new());
    assert_eq!(tree(&support::fixture("facades")), before);
}

#[test]
fn a_mock_facade_never_sits_in_the_project_root() {
    let report = support::run("facade-root");
    let mocked = &report.files[0];
    assert_eq!(mocked.tests[0].status, TestStatus::Passed, "{mocked:?}");
}

#[test]
fn an_empty_or_relative_tmpdir_never_puts_a_facade_in_the_root() {
    for tmpdir in [".", ""] {
        support::binary(&support::fixture("facade-root"))
            .env("TMPDIR", tmpdir)
            .assert()
            .code(0);
    }
}

#[test]
fn a_relative_temp_dir_is_refused_before_any_spec_runs() {
    let options = support::options("facade-root", Path::new("relative-temp"));
    let error = compact_test::run(&options, &mut ()).unwrap_err();
    assert!(
        matches!(&error, compact_test::Error::Relative { path } if path == Path::new("relative-temp")),
        "{error:?}"
    );
}

#[test]
fn a_spec_cannot_import_the_runner_modules() {
    let report = support::run("internal-modules");
    for relative in ["reset.test.ts", "engine-url.test.ts"] {
        let reset = file(&report, relative);
        let load: Vec<(FileErrorKind, &str)> = reset
            .errors
            .iter()
            .map(|error| (error.kind, error.failure.message.as_str()))
            .collect();
        assert_eq!(load.len(), 1, "{reset:?}");
        assert_eq!(load[0].0, FileErrorKind::Load, "{relative}");
        assert!(
            load[0].1.contains("compact-test/internal/runner"),
            "{relative}: {load:?}"
        );
    }
    let in_test = file(&report, "in-test.test.ts");
    assert_eq!(in_test.tests[0].status, TestStatus::Failed);
    let message = first_messages(in_test)[0].clone().unwrap_or_default();
    assert!(
        message.contains("compact-test/internal/expect"),
        "{message}"
    );
    assert_eq!(report.exit_code(false), 1);
}

#[test]
fn a_mocked_package_is_never_evaluated() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("mock-boundary", temp.path());
    options.filters = vec![s("never-evaluated")];
    let report = support::run_with(&options);
    assert_eq!(
        statuses(&report.files[0]),
        [
            (
                s("gives the mock to a dynamic import from the spec"),
                TestStatus::Passed
            ),
            (
                s("gives the mock to a static import in source"),
                TestStatus::Passed
            ),
            (s("ran the factory once"), TestStatus::Passed),
        ]
    );
}

#[test]
fn requiring_a_mocked_package_never_gives_the_real_one() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("mock-boundary", temp.path());
    options.filters = vec![s("require")];
    let report = support::run_with(&options);
    assert_eq!(
        report.files[0].tests[0].status,
        TestStatus::Passed,
        "{:?}",
        report.files[0]
    );
}

#[test]
fn vi_mock_refuses_unsupported_inputs() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("mock-boundary", temp.path());
    options.filters = vec![s("refusals")];
    let report = support::run_with(&options);
    let refusals = &report.files[0];
    assert_eq!(refusals.tests.len(), 11);
    let messages = first_messages(refusals);
    for (test, message) in refusals.tests.iter().zip(&messages) {
        assert_eq!(test.status, TestStatus::Failed, "{test:?}");
        assert!(
            message.as_deref().unwrap_or_default().contains("vi.mock"),
            "{}: {message:?}",
            test.title
        );
    }
    let refused = |name| {
        Some(format!(
            "TypeError: compact-test: vi.mock supports bare package specifiers only; got '{name}'"
        ))
    };
    assert_eq!(
        messages[3..6],
        [refused("node:fs"), refused("fs"), refused("fs/promises")]
    );
    assert_eq!(
        messages[9..],
        [
            refused("engine:@openzeppelin/compact-simulator"),
            refused("engine-main:compact-test"),
        ]
    );
}

#[test]
fn the_mock_op_refuses_what_vi_mock_refuses() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("mock-boundary", temp.path());
    options.filters = vec![s("internal-mock")];
    let report = support::run_with(&options);
    let calls = &report.files[0];
    assert_eq!(calls.status(), FileStatus::Failed);
    let (real, refusals) = calls.tests.split_last().unwrap();
    assert_eq!(refusals.len(), 14);
    for (test, message) in refusals.iter().zip(first_messages(calls)) {
        assert_eq!(test.status, TestStatus::Failed, "{test:?}");
        assert!(
            message
                .unwrap_or_default()
                .contains("vi.mock supports bare package specifiers only"),
            "{test:?}"
        );
    }
    assert_eq!(real.status, TestStatus::Passed, "{real:?}");
}

#[test]
fn ops_reject_wrong_arguments_without_aborting() {
    let report = support::run("ops");
    let ops = &report.files[0];
    assert!(
        ops.tests
            .iter()
            .all(|test| test.status == TestStatus::Passed),
        "{:?}",
        ops.tests
    );
    assert_eq!(ops.tests.len(), 9);
    // The forged unhandled error still fails the file.
    assert_eq!(ops.unhandled.len(), 1, "{:?}", ops.unhandled);
    assert_eq!(ops.unhandled[0].failure.message, "forged");
    assert_eq!(ops.status(), FileStatus::Failed);
}
