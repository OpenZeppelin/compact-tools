//! Parallel files: the same results on any number of workers, and nothing shared between
//! files.

mod support;

use std::num::NonZeroUsize;

use compact_test::{RunReport, TestStatus};

/// Everything in a report except times.
fn summary(report: &RunReport) -> Vec<String> {
    let mut lines = Vec::new();
    for file in &report.files {
        lines.push(format!("file {} {:?}", file.relative, file.status()));
        for test in &file.tests {
            let first = test.failures.first().map(compact_test::Failure::headline);
            lines.push(format!(
                "  {} {:?} {first:?}",
                test.full_name(),
                test.status
            ));
        }
        for error in &file.errors {
            lines.push(format!(
                "  error {:?} {}",
                error.kind,
                error.failure.headline()
            ));
        }
        for error in &file.unhandled {
            let headline = error.failure.headline();
            lines.push(format!(
                "  unhandled {:?} {headline} {:?}",
                error.kind, error.test
            ));
        }
    }
    lines
}

fn run_with_jobs(jobs: usize) -> RunReport {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("parallel", temp.path());
    options.jobs = NonZeroUsize::new(jobs).unwrap();
    support::run_with(&options)
}

#[test]
fn four_jobs_report_what_one_job_reports() {
    let serial = run_with_jobs(1);
    let parallel = run_with_jobs(4);
    assert_eq!(summary(&parallel), summary(&serial));
    let names: Vec<&str> = parallel.files.iter().map(|f| f.relative.as_str()).collect();
    assert_eq!(
        names,
        [
            "a-pass.test.ts",
            "b-fail.test.ts",
            "c-skip.test.ts",
            "d-unhandled.test.ts",
            "e-mock.test.ts",
            "f-mock.test.ts",
            "g-global.test.ts",
            "h-isolated.test.ts",
            "i-stop.test.ts",
        ]
    );
}

#[test]
fn files_share_no_globals_or_mocks() {
    let report = run_with_jobs(4);
    for name in [
        "e-mock.test.ts",
        "f-mock.test.ts",
        "g-global.test.ts",
        "h-isolated.test.ts",
    ] {
        let file = support::file(&report, name);
        assert_eq!(file.tests[0].status, TestStatus::Passed, "{name}: {file:?}");
    }
    let stopped = support::file(&report, "i-stop.test.ts");
    assert_eq!(stopped.tests[0].status, TestStatus::Failed);
    assert_eq!(report.exit_code(false), 1);
}
