//! Compares a run of `fixtures/recorded/<group>` with the verdicts vitest gave the same
//! specs, recorded in `<name>.expected.json` next to them.

use std::collections::BTreeMap;

use compact_test::{FileErrorKind, FileReport, FileStatus, RunOptions, RunReport, TestStatus};
use serde::Deserialize;

/// What vitest reported for one run.
#[derive(Debug, Deserialize)]
struct Expected {
    rc: u8,
    unhandled: usize,
    files: Vec<ExpectedFile>,
}

#[derive(Debug, Deserialize)]
struct ExpectedFile {
    file: String,
    status: String,
    message: Option<String>,
    tests: Vec<ExpectedTest>,
}

#[derive(Debug, Deserialize)]
struct ExpectedTest {
    name: String,
    /// vitest's status, `pending` included: a test that did not run, though not
    /// skipped.
    status: String,
    message: Option<String>,
}

/// One recorded run: the fixture group, the expectation's name, the file filter and any
/// options beyond the pinned ones.
pub struct Case<'a> {
    pub group: &'a str,
    pub name: &'a str,
    pub filter: &'a str,
    pub configure: fn(&mut RunOptions),
    /// Deliberate differences from vitest, each listed in the fixtures README.
    pub differences: &'a [Difference<'a>],
}

/// Where compact-test reports something else than vitest, on purpose.
pub enum Difference<'a> {
    /// The test's status and first message line.
    Test {
        name: &'a str,
        status: TestStatus,
        message: Option<&'a str>,
    },
    /// The exit code.
    ExitCode(u8),
    /// The number of unhandled errors over the run.
    Unhandled(usize),
}

/// A test's status and first message line, as compared.
type Row = (String, TestStatus, Option<String>);

/// Per-test differences by full name.
type Overrides<'a> = BTreeMap<&'a str, (TestStatus, Option<String>)>;

impl Case<'_> {
    /// Runs the case and asserts every status, first message line, file status, the
    /// unhandled count and the exit code against the recording.
    pub fn check(&self) -> RunReport {
        let dir = super::fixture("recorded").join(self.group);
        let json = std::fs::read_to_string(dir.join(format!("{}.expected.json", self.name)))
            .unwrap_or_else(|error| panic!("{}: {error}", self.name));
        let expected: Expected = serde_json::from_str(&json).unwrap();

        let temp = tempfile::tempdir().unwrap();
        let mut options = RunOptions::new(&dir, &dir, temp.path());
        options.env = Vec::new();
        options.ci = false;
        options.jobs = std::num::NonZeroUsize::MIN;
        options.color = false;
        options.filters = vec![self.filter.to_owned()];
        (self.configure)(&mut options);
        let report = super::run_with(&options);

        let files: Vec<&str> = report.files.iter().map(|f| f.relative.as_str()).collect();
        let expected_files: Vec<&str> = expected.files.iter().map(|f| f.file.as_str()).collect();
        assert_eq!(files, expected_files, "{}: files", self.name);

        let mut overrides = Overrides::new();
        let mut rc = expected.rc;
        let mut unhandled = expected.unhandled;
        for difference in self.differences {
            match difference {
                Difference::Test {
                    name,
                    status,
                    message,
                } => {
                    overrides.insert(*name, (*status, message.map(str::to_owned)));
                }
                Difference::ExitCode(code) => rc = *code,
                Difference::Unhandled(count) => unhandled = *count,
            }
        }

        let mut used = 0;
        for (actual, recorded) in report.files.iter().zip(&expected.files) {
            used += self.check_file(actual, recorded, &overrides);
        }
        assert_eq!(used, overrides.len(), "{}: unused differences", self.name);

        let got: usize = report.files.iter().map(|f| f.unhandled.len()).sum();
        assert_eq!(got, unhandled, "{}: unhandled", self.name);
        assert_eq!(report.exit_code(false), rc, "{}: exit code", self.name);
        report
    }

    /// Compares one file; returns how many differences it used.
    fn check_file(
        &self,
        actual: &FileReport,
        recorded: &ExpectedFile,
        overrides: &Overrides,
    ) -> usize {
        let mut used = 0;
        let want: Vec<Row> = recorded
            .tests
            .iter()
            .map(|test| {
                if let Some((status, message)) = overrides.get(test.name.as_str()) {
                    used += 1;
                    return (test.name.clone(), *status, message.clone());
                }
                (test.name.clone(), self.status(test), test.message.clone())
            })
            .collect();
        assert_eq!(
            actual.tests.len(),
            want.len(),
            "{}: {} test count",
            self.name,
            actual.relative
        );
        let mismatches: Vec<String> = actual
            .tests
            .iter()
            .zip(super::first_messages(actual))
            .zip(&want)
            .filter_map(|((test, message), wanted)| {
                let message = if wanted.2.as_deref() == Some("*") {
                    message.map(|_| "*".to_owned())
                } else {
                    message
                };
                let got = (test.full_name(), test.status, message);
                (got != *wanted).then(|| format!("got {got:?}\nwant {wanted:?}"))
            })
            .collect();
        assert!(
            mismatches.is_empty(),
            "{}: {}\n{}",
            self.name,
            actual.relative,
            mismatches.join("\n")
        );

        // vitest passes a file whose only failure is an unhandled error; compact-test
        // fails it.
        let want_status = if recorded.status == "failed" || !actual.unhandled.is_empty() {
            FileStatus::Failed
        } else {
            FileStatus::Passed
        };
        assert_eq!(
            actual.status(),
            want_status,
            "{}: {} status",
            self.name,
            actual.relative
        );

        // vitest gives a file a message for a load error or a file with no test.
        let message = actual
            .errors
            .iter()
            .find(|error| match error.kind {
                FileErrorKind::Load => true,
                FileErrorKind::Suite => error.suite.is_empty(),
                FileErrorKind::Stopped | FileErrorKind::Engine => false,
            })
            .map(|error| first_line(&error.failure.message));
        if recorded.message.as_deref() != Some("*") {
            assert_eq!(
                message, recorded.message,
                "{}: {} message",
                self.name, actual.relative
            );
        }
        used
    }

    fn status(&self, test: &ExpectedTest) -> TestStatus {
        match test.status.as_str() {
            "passed" => TestStatus::Passed,
            "failed" => TestStatus::Failed,
            "skipped" => TestStatus::Skipped,
            "todo" => TestStatus::Todo,
            other => panic!(
                "{}: {} is {other}: list it as a difference",
                self.name, test.name
            ),
        }
    }
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().to_owned()
}

/// No options beyond the pinned ones.
pub fn pinned(_: &mut RunOptions) {}
