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

/// The exit code, stderr and JSON `success` of the binary run in `cwd` with `args`.
fn outcome(cwd: &std::path::Path, args: &[&str]) -> (i32, String, bool) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("report.json");
    let output = support::binary(cwd)
        .args(args)
        .arg("--json")
        .arg(&path)
        .output()
        .unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    // A yarn install links the simulator package into the checkout's root `node_modules`,
    // above every fixture, so its notice depends on the checkout; `simulator.rs` tests it.
    let mut stderr = String::new();
    for line in String::from_utf8_lossy(&output.stderr).lines() {
        if !line.starts_with("compact-test: specs get the built-in ") {
            stderr.push_str(line);
            stderr.push('\n');
        }
    }
    (
        output.status.code().unwrap(),
        stderr,
        json["success"].as_bool().unwrap(),
    )
}

#[test]
fn a_run_in_which_nothing_ran_exits_one_and_says_why() {
    let basic = support::fixture("basic");
    let no_file = "compact-test: no test file matched the filters: nope, zzz\n";
    let no_test = "compact-test: no test matched -t \"zzz\"\n";
    let no_include = "compact-test: no test file matched [test] include\n";
    let empty = project("[test]\ninclude = [\"nothing/**/*.test.ts\"]");
    let cases: [(&std::path::Path, &[&str], &str); 3] = [
        (&basic, &["nope", "zzz"], no_file),
        (&basic, &["-t", "zzz"], no_test),
        (empty.path(), &[], no_include),
    ];
    for (cwd, args, reason) in cases {
        let reason = reason.to_owned();
        assert_eq!(outcome(cwd, args), (1, reason.clone(), false), "{args:?}");
        let passing = [args, &["--pass-with-no-tests"]].concat();
        assert_eq!(outcome(cwd, &passing), (0, reason, true), "{args:?}");
    }
    assert_eq!(
        outcome(&basic, &["-t", "compares"]),
        (0, String::new(), true)
    );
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

/// A directory holding `compact.toml` with `table` and a spec that prints when it runs.
fn project(table: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("compact.toml"), table).unwrap();
    std::fs::write(
        dir.path().join("ran.test.ts"),
        "import { it } from 'vitest';\nconsole.log('SPEC RAN');\nit('runs', () => {});\n",
    )
    .unwrap();
    dir
}

#[test]
fn every_invalid_config_exits_two_before_any_spec_runs() {
    let invalid = [
        "[test",
        "[test]\nunknown = 1",
        "[test.x]",
        "[test]\ninclude = \"a\"",
        "[test]\ninclude = []",
        "[test]\ninclude = [\"[\"]",
        "[test]\nexclude = [\"[\"]",
        "[test]\ntest_timeout = \"1\"",
        "[test]\ntest_timeout = 1.5",
        "[test]\ntest_timeout = 0",
        "[test]\ntest_timeout = 2147483648",
        "[test]\nhook_timeout = -1",
        "[test.env]\n\"\" = \"a\"",
        "[test.env]\n\"A=B\" = \"a\"",
        "[test.env]\nA = 1",
        "[test.env]\nA = true",
        "[test.env]\nA = { b = 1 }",
        "[test]\nsimulator = \"Builtin\"",
        "[test]\nsimulator = \"\"",
        "[test]\nsimulator = true",
    ];
    for table in invalid {
        let dir = project(table);
        let report = dir.path().join("report.json");
        let output = support::binary(dir.path())
            .arg("--json")
            .arg(&report)
            .assert()
            .code(2)
            .get_output()
            .clone();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!stdout.contains("SPEC RAN"), "{table}: {stdout}");
        assert!(stderr.contains("compact.toml"), "{table}: {stderr}");
        assert!(!report.exists(), "{table}");
    }
    let valid = project("[test]\ntest_timeout = 1000");
    support::binary(valid.path()).assert().code(0);
}

#[test]
fn the_cli_timeout_overrides_the_config_timeout() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("compact.toml"),
        "[test]\ntest_timeout = 10000\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("never.test.ts"),
        "import { it } from 'vitest';\nit('never settles', () => new Promise(() => {}));\n",
    )
    .unwrap();
    let mut options = compact_test::RunOptions::new(dir.path(), dir.path(), dir.path());
    options.test_timeout = Some(50);
    let report = support::run_with(&options);
    assert_eq!(
        support::first_messages(&report.files[0]),
        [Some("TestTimeoutError: Test timed out in 50ms.".to_owned())]
    );
}

#[test]
fn discovered_files_are_under_the_root_and_listed_once() {
    let outer = tempfile::tempdir().unwrap();
    let root = outer.path().join("root");
    for path in [
        "a.test.ts",
        "unit/b.test.ts",
        "node_modules/pkg/c.test.ts",
        ".git/d.test.ts",
    ] {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            "import { it } from 'vitest';\nit('runs', () => {});\n",
        )
        .unwrap();
    }
    std::fs::write(outer.path().join("outside.test.ts"), "").unwrap();
    std::fs::write(
        root.join("compact.toml"),
        "[test]\ninclude = [\"**/*.test.ts\", \"unit/**/*.test.ts\", \"../*.test.ts\"]\n",
    )
    .unwrap();
    let options = compact_test::RunOptions::new(&root, &root, outer.path());
    let report = support::run_with(&options);
    let names: Vec<&str> = report.files.iter().map(|f| f.relative.as_str()).collect();
    assert_eq!(names, ["a.test.ts", "unit/b.test.ts"]);
}

/// `<temp>/root` holding `real/a.test.ts` and links to it: `file-link.test.ts`,
/// `helper-link.ts` (outside `include`), `dir-link` (to `real/`) and
/// `node_modules/link.test.ts` (excluded).
#[cfg(unix)]
fn linked_project() -> tempfile::TempDir {
    let outer = tempfile::tempdir().unwrap();
    let root = outer.path().join("root");
    std::fs::create_dir_all(root.join("real")).unwrap();
    std::fs::create_dir_all(root.join("node_modules")).unwrap();
    let spec = root.join("real/a.test.ts");
    std::fs::write(
        &spec,
        "import { it } from 'vitest';\nit('runs', () => {});\n",
    )
    .unwrap();
    for link in [
        "file-link.test.ts",
        "helper-link.ts",
        "node_modules/link.test.ts",
    ] {
        std::os::unix::fs::symlink(&spec, root.join(link)).unwrap();
    }
    std::os::unix::fs::symlink(root.join("real"), root.join("dir-link")).unwrap();
    outer
}

/// Records the skipped symlinks a run reports.
#[derive(Default)]
struct SkippedLinks(Vec<String>);

impl compact_test::Listener for SkippedLinks {
    fn skipped_symlink(&mut self, relative: &str) {
        self.0.push(relative.to_owned());
    }
}

#[cfg(unix)]
#[test]
fn each_symlink_that_could_hold_a_spec_is_reported_skipped() {
    let outer = linked_project();
    let root = outer.path().join("root");
    let cases: [(&[&str], &[&str]); 3] = [
        (&[], &["dir-link", "file-link.test.ts"]),
        (&["file-link"], &["file-link.test.ts"]),
        (&["dir-link/a"], &["dir-link"]),
    ];
    for (filters, wanted) in cases {
        let mut options = compact_test::RunOptions::new(&root, &root, outer.path());
        options.env = Vec::new();
        options.ci = false;
        options.jobs = std::num::NonZeroUsize::MIN;
        options.filters = filters.iter().map(|f| (*f).to_owned()).collect();
        let mut listener = SkippedLinks::default();
        let report = compact_test::run(&options, &mut listener).unwrap();
        assert_eq!(listener.0, wanted, "{filters:?}");
        if filters.is_empty() {
            let names: Vec<&str> = report.files.iter().map(|f| f.relative.as_str()).collect();
            assert_eq!(names, ["real/a.test.ts"]);
        }
    }
}

#[cfg(unix)]
#[test]
fn the_binary_names_each_skipped_symlink_on_stderr() {
    let outer = linked_project();
    let root = outer.path().join("root");
    let wanted = "compact-test: skipped symlink dir-link (symlinks are not followed)\n\
                  compact-test: skipped symlink file-link.test.ts (symlinks are not followed)\n";
    for args in [&[][..], &["--json", "-"]] {
        let output = support::binary(&root).args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&output.stderr), wanted, "{args:?}");
    }
}
