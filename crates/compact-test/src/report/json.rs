//! The JSON report: vitest's `--reporter=json` field names, so one parser reads both, plus
//! the unhandled errors vitest's JSON leaves out.
//!
//! Values that differ from vitest's:
//! - `numFailedTestSuites` counts failed files only, and `numPassedTestSuites` is the rest
//!   of `numTotalTestSuites`. vitest also counts each `describe` above a failed test; the
//!   report keeps no `describe` identity to count them by.
//! - A file's `message` holds its file and suite errors. vitest leaves it empty for a
//!   failed `beforeAll` or an empty `describe`.
//! - A file whose only failure is an unhandled error is `failed`.
//!
//! A file where no test ran (every test skipped, todo or left out by `-t`) is `passed`
//! here, as in vitest's JSON, while the terminal summary counts it as skipped.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::result::{Failure, FileReport, FileStatus, RunReport, TestStatus, UnhandledKind};

/// The report as JSON. `success` is true exactly when the exit code is 0.
#[must_use]
pub fn to_json(report: &RunReport, pass_with_no_tests: bool) -> Value {
    let counts = report.counts();
    let describes: usize = report.files.iter().map(|file| file.describes).sum();
    let total_suites = report.files.len() + describes;
    let failed_suites = report
        .files
        .iter()
        .filter(|file| file.status() == FileStatus::Failed)
        .count();
    let unhandled: usize = report.files.iter().map(|file| file.unhandled.len()).sum();
    json!({
        "numTotalTestSuites": total_suites,
        "numPassedTestSuites": total_suites - failed_suites,
        "numFailedTestSuites": failed_suites,
        "numPendingTestSuites": 0,
        "numTotalTests": counts.total(),
        "numPassedTests": counts.passed,
        "numFailedTests": counts.failed,
        "numPendingTests": counts.skipped,
        "numTodoTests": counts.todo,
        "numUnhandledErrors": unhandled,
        "startTime": millis(report.start),
        "success": report.exit_code(pass_with_no_tests) == 0,
        "testResults": report.files.iter().map(file_json).collect::<Vec<_>>(),
    })
}

fn file_json(file: &FileReport) -> Value {
    let message = file
        .errors
        .iter()
        .map(|error| error.failure.headline())
        .collect::<Vec<_>>()
        .join("\n\n");
    let start = millis(file.start);
    let status = match file.status() {
        FileStatus::Passed => "passed",
        FileStatus::Failed => "failed",
    };
    json!({
        "name": file.path.to_string_lossy(),
        "status": status,
        "message": message,
        "startTime": start,
        "endTime": start + file.duration.as_secs_f64() * 1000.0,
        "assertionResults": file.tests.iter().map(|test| {
            let mut full_name = test.ancestors.clone();
            full_name.push(test.title.clone());
            json!({
                "ancestorTitles": test.ancestors,
                "title": test.title,
                "fullName": full_name.join(" "),
                "status": status_name(test.status),
                "duration": test.duration_ms,
                "failureMessages": test.failures.iter().map(failure_message).collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
        "unhandledErrors": file.unhandled.iter().map(|error| json!({
            "kind": match error.kind {
                UnhandledKind::Exception => "exception",
                UnhandledKind::Rejection => "rejection",
            },
            "name": error.failure.name,
            "message": error.failure.message,
            "stack": error.failure.stack,
            "test": error.test,
        })).collect::<Vec<_>>(),
    })
}

fn status_name(status: TestStatus) -> &'static str {
    match status {
        TestStatus::Passed => "passed",
        TestStatus::Failed => "failed",
        TestStatus::Skipped => "skipped",
        TestStatus::Todo => "todo",
    }
}

/// `Name: message`, then the stack frames, as vitest's `failureMessages` hold them.
fn failure_message(failure: &Failure) -> String {
    match &failure.stack {
        Some(stack) => format!("{}\n{stack}", failure.headline()),
        None => failure.headline(),
    }
}

fn millis(time: SystemTime) -> f64 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs_f64()
        * 1000.0
}
