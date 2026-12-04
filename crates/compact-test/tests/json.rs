//! The JSON report: vitest's shape, counts that match the listed statuses, and the
//! binary's `--json` modes.

mod support;

use compact_test::report::json::to_json;
use serde_json::Value;

fn statuses(json: &Value) -> Vec<String> {
    json["testResults"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|file| file["assertionResults"].as_array().unwrap().clone())
        .map(|test| test["status"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn json_counts_equal_the_listed_statuses() {
    let report = support::run("parallel");
    let json = to_json(&report, false);
    let listed = statuses(&json);
    let count = |status: &str| listed.iter().filter(|s| *s == status).count();
    assert_eq!(json["numTotalTests"], listed.len());
    assert_eq!(json["numPassedTests"], count("passed"));
    assert_eq!(json["numFailedTests"], count("failed"));
    assert_eq!(json["numPendingTests"], count("skipped"));
    assert_eq!(json["numTodoTests"], count("todo"));
    assert_eq!(json["numUnhandledErrors"], 1);
    assert_eq!(json["numTotalTestSuites"], 9);
    assert_eq!(json["success"], false);

    let files = json["testResults"].as_array().unwrap();
    let unhandled = files
        .iter()
        .find(|file| {
            file["name"]
                .as_str()
                .unwrap()
                .ends_with("d-unhandled.test.ts")
        })
        .unwrap();
    assert_eq!(unhandled["status"], "failed");
    assert_eq!(unhandled["assertionResults"][0]["status"], "passed");
    assert_eq!(unhandled["unhandledErrors"][0]["message"], "floating");
    let failing = files
        .iter()
        .find(|file| file["name"].as_str().unwrap().ends_with("b-fail.test.ts"))
        .unwrap();
    let message = failing["assertionResults"][0]["failureMessages"][0]
        .as_str()
        .unwrap();
    assert!(
        message.starts_with(
            "AssertionError: expected 1 to be 2 // Object.is equality\nat b-fail.test.ts:4:13"
        ),
        "{message}"
    );
    assert_eq!(failing["assertionResults"][0]["fullName"], "fails");
}

#[test]
fn suite_count_is_files_plus_describes() {
    let report = support::run("hooks");
    let json = to_json(&report, false);
    // 3 files; order.test.ts has outer, inner, check; throws.test.ts four; suite-errors two.
    assert_eq!(json["numTotalTestSuites"], 3 + 3 + 4 + 2);
}

#[test]
fn success_in_the_json_is_true_exactly_when_the_exit_code_is_zero() {
    let passing = support::run("only");
    assert_eq!(passing.exit_code(false), 0);
    assert_eq!(to_json(&passing, false)["success"], true);
    let failing = support::run("basic");
    assert_eq!(failing.exit_code(false), 1);
    assert_eq!(to_json(&failing, false)["success"], false);
}

#[test]
fn json_to_stdout_prints_only_the_report() {
    let output = support::binary(&support::fixture("parallel"))
        .args(["--json", "-", "a-pass", "b-fail"])
        .assert()
        .code(1)
        .get_output()
        .clone();
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["numTotalTests"], 2);

    // A spec that prints to the console: stdout still holds the report alone.
    let output = support::binary(&support::fixture("filter"))
        .args(["--json", "-"])
        .assert()
        .code(0)
        .get_output()
        .clone();
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["numPassedTests"], 2);
}

#[test]
fn a_json_file_is_written_beside_the_terminal_report() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("report.json");
    support::binary(&support::fixture("parallel"))
        .args(["a-pass", "--json"])
        .arg(&path)
        .assert()
        .code(0);
    let json: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(json["success"], true);
}

#[test]
fn an_unwritable_json_path_exits_two() {
    let output = support::binary(&support::fixture("parallel"))
        .args(["a-pass", "--json", "/nonexistent-dir/report.json"])
        .assert()
        .code(2)
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("cannot write report"), "{stderr}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_json_report_stdout_cannot_take_exits_two() {
    let full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    let output = std::process::Command::new(assert_cmd::cargo::cargo_bin("compact-test"))
        .args(["--color", "never", "--jobs", "1", "a-pass", "--json", "-"])
        .current_dir(support::fixture("parallel"))
        .env_clear()
        .stdout(full)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(
        stderr.contains("cannot write the report to stdout"),
        "{stderr}"
    );
}
