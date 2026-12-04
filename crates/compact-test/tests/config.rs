//! The `[test]` table, the environment specs see, and the binary's exit codes for
//! config and usage errors.

mod support;

use compact_test::TestStatus;

use support::{file, statuses};

fn pinned_env() -> Vec<(String, String)> {
    vec![
        ("PINNED".to_owned(), "host".to_owned()),
        ("OVERRIDE".to_owned(), "host".to_owned()),
    ]
}

#[test]
fn a_spec_sees_exactly_the_given_env() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("config/env", temp.path());
    options.env = pinned_env();
    let report = support::run_with(&options);
    let names: Vec<&str> = report.files.iter().map(|f| f.relative.as_str()).collect();
    assert_eq!(names, ["specs/env.test.ts"]);
    assert_eq!(
        statuses(file(&report, "specs/env.test.ts")),
        [(
            "sees the given environment with [test.env] on top".to_owned(),
            TestStatus::Passed
        )],
        "{:?}",
        report.files[0].tests[0].failures
    );
}

#[test]
fn test_env_overrides_the_host_value() {
    support::binary(&support::fixture("config/env"))
        .envs(pinned_env())
        .assert()
        .code(0);
}

#[cfg(unix)]
#[test]
fn a_non_utf8_host_variable_is_skipped() {
    use std::os::unix::ffi::OsStrExt;
    let value = std::ffi::OsStr::from_bytes(b"\xff");
    support::binary(&support::fixture("config/env"))
        .envs(pinned_env())
        .env("NOT_UTF8", value)
        .assert()
        .code(0);
}

#[test]
fn an_unparsable_compact_toml_exits_two_before_any_spec_runs() {
    let output = support::binary(&support::fixture("config/broken"))
        .assert()
        .code(2)
        .get_output()
        .clone();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stdout.contains("SPEC RAN"), "{stdout}");
    assert!(stderr.contains("cannot parse config"), "{stderr}");
}

#[test]
fn a_filter_matching_no_file_exits_one() {
    let basic = support::fixture("basic");
    support::binary(&basic).arg("nope").assert().code(1);
    support::binary(&basic)
        .args(["nope", "--pass-with-no-tests"])
        .assert()
        .code(0);
}

#[test]
fn a_root_that_is_missing_or_a_file_exits_two() {
    let basic = support::fixture("basic");
    support::binary(&basic)
        .args(["--root", "no-such-dir"])
        .assert()
        .code(2);
    support::binary(&basic)
        .args(["--root", "passing.test.ts"])
        .assert()
        .code(2);
    support::binary(&support::fixture("."))
        .args(["--root", "basic", "passing"])
        .assert()
        .code(0);
}

#[test]
fn every_invalid_flag_exits_two_before_any_spec_runs() {
    let invalid: [&[&str]; 9] = [
        &["--no-such-flag"],
        &["--color", "sometimes"],
        &["--test-timeout", "0"],
        &["--test-timeout", "2147483648"],
        &["--hook-timeout", "0"],
        &["--hook-timeout", "-1"],
        &["--jobs", "0"],
        &["--jobs", "-1"],
        &["--root"],
    ];
    for args in invalid {
        let output = support::bare_binary(&support::fixture("filter"))
            .args(args)
            .assert()
            .code(2)
            .get_output()
            .clone();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(!stdout.contains("SPEC RAN"), "{args:?}: {stdout}");
    }
}
