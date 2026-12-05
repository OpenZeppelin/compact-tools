//! What a run reports: one [`FileReport`] per spec file, gathered in a [`RunReport`].

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

/// Every file of a run, in byte order of their root-relative paths.
#[derive(Clone, Debug)]
pub struct RunReport {
    /// The files, sorted by [`FileReport::relative`].
    pub files: Vec<FileReport>,
    /// When the run started.
    pub start: SystemTime,
    /// Wall time of the whole run.
    pub duration: Duration,
    /// Whether a test name pattern filtered the run.
    pub name_pattern: bool,
}

impl RunReport {
    /// The process exit code: 0 when at least one file ran and none failed, 1 otherwise.
    ///
    /// No file at all, or a name pattern that selected no test, is 1 unless
    /// `pass_with_no_tests`.
    #[must_use]
    pub fn exit_code(&self, pass_with_no_tests: bool) -> u8 {
        if self.files.is_empty() {
            return u8::from(!pass_with_no_tests);
        }
        if self
            .files
            .iter()
            .any(|file| file.status() == FileStatus::Failed)
        {
            return 1;
        }
        let selected = self
            .files
            .iter()
            .flat_map(|file| &file.tests)
            .any(|test| matches!(test.status, TestStatus::Passed | TestStatus::Failed));
        u8::from(self.name_pattern && !selected && !pass_with_no_tests)
    }

    /// Test counts over every file.
    #[must_use]
    pub fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        for file in &self.files {
            for test in &file.tests {
                counts.add(test.status);
            }
        }
        counts
    }
}

/// Tests per status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Tests that passed.
    pub passed: usize,
    /// Tests that failed.
    pub failed: usize,
    /// Tests that were skipped.
    pub skipped: usize,
    /// Tests marked todo.
    pub todo: usize,
}

impl Counts {
    fn add(&mut self, status: TestStatus) {
        match status {
            TestStatus::Passed => self.passed += 1,
            TestStatus::Failed => self.failed += 1,
            TestStatus::Skipped => self.skipped += 1,
            TestStatus::Todo => self.todo += 1,
        }
    }

    /// All tests.
    #[must_use]
    pub fn total(&self) -> usize {
        self.passed + self.failed + self.skipped + self.todo
    }
}

/// One spec file's results.
#[derive(Clone, Debug)]
pub struct FileReport {
    /// Absolute path.
    pub path: PathBuf,
    /// Path relative to the test root, with `/` separators.
    pub relative: String,
    /// Every planned test once, in declaration order.
    pub tests: Vec<TestReport>,
    /// Errors that belong to the file rather than to one test.
    pub errors: Vec<FileError>,
    /// Uncaught exceptions and unhandled rejections, in arrival order.
    pub unhandled: Vec<UnhandledError>,
    /// Console output, in arrival order.
    pub console: Vec<ConsoleChunk>,
    /// `describe` blocks the file registered.
    pub describes: usize,
    /// When the file started.
    pub start: SystemTime,
    /// Wall time of the file.
    pub duration: Duration,
}

impl FileReport {
    /// `Failed` when the file has a file error, an unhandled error or a failed test.
    #[must_use]
    pub fn status(&self) -> FileStatus {
        let failed = !self.errors.is_empty()
            || !self.unhandled.is_empty()
            || self
                .tests
                .iter()
                .any(|test| test.status == TestStatus::Failed);
        if failed {
            FileStatus::Failed
        } else {
            FileStatus::Passed
        }
    }
}

/// A file's overall result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    /// Nothing failed.
    Passed,
    /// A test, a hook, the load or the runtime failed, or an error went unhandled.
    Failed,
}

/// One test.
#[derive(Clone, Debug)]
pub struct TestReport {
    /// The enclosing `describe` names, outermost first.
    pub ancestors: Vec<String>,
    /// The test's own name.
    pub title: String,
    /// Its result.
    pub status: TestStatus,
    /// Time in the test body, measured in Rust.
    pub duration_ms: f64,
    /// Why it failed, the first error first. Empty unless `Failed`.
    pub failures: Vec<Failure>,
}

impl TestReport {
    /// Ancestors and title joined with `" > "`, as `-t` matches it.
    #[must_use]
    pub fn full_name(&self) -> String {
        let mut parts = self.ancestors.clone();
        parts.push(self.title.clone());
        parts.join(" > ")
    }
}

/// A test's result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TestStatus {
    /// It ran and nothing failed.
    Passed,
    /// It ran and something failed, or it was planned and never ran.
    Failed,
    /// It was not run: `.skip`, `skipIf`, `runIf`, `.only` elsewhere, `-t`, or a failed
    /// `beforeAll`.
    Skipped,
    /// `it.todo`.
    Todo,
}

/// An error as reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The error class, such as `AssertionError`.
    pub name: String,
    /// The message.
    pub message: String,
    /// An expected-against-received line diff.
    pub diff: Option<String>,
    /// Stack frames, one per line, with runner frames removed and spec paths relative to
    /// the root.
    pub stack: Option<String>,
}

impl Failure {
    /// A failure with no diff and no stack.
    #[must_use]
    pub fn new(name: &str, message: impl Into<String>) -> Self {
        Self {
            name: name.to_owned(),
            message: message.into(),
            diff: None,
            stack: None,
        }
    }

    /// `Name: message`.
    #[must_use]
    pub fn headline(&self) -> String {
        format!("{}: {}", self.name, self.message)
    }
}

/// An error that fails a file without belonging to a single test.
#[derive(Clone, Debug)]
pub struct FileError {
    /// Where it came from.
    pub kind: FileErrorKind,
    /// The `describe` names leading to the suite it belongs to; empty for the file.
    pub suite: Vec<String>,
    /// The error.
    pub failure: Failure,
}

/// Where a file error came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileErrorKind {
    /// The spec failed to load or threw while collecting.
    Load,
    /// A `beforeAll` or `afterAll` failed, a `describe` registered no test, or the file
    /// registered nothing.
    Suite,
    /// The runner stopped a file that did not yield.
    Stopped,
    /// The runtime failed, or the runner itself misbehaved.
    Engine,
}

/// An uncaught exception or unhandled rejection.
#[derive(Clone, Debug)]
pub struct UnhandledError {
    /// Which of the two.
    pub kind: UnhandledKind,
    /// The error.
    pub failure: Failure,
    /// The full name of the test running when it arrived, if any.
    pub test: Option<String>,
}

/// The two kinds of unhandled error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnhandledKind {
    /// An exception no code caught.
    Exception,
    /// A rejected promise no code handled.
    Rejection,
}

/// Console output written while one test, or no test, was running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleChunk {
    /// The stream written to.
    pub stream: compact_engine::Stream,
    /// The full name of the running test, if any.
    pub test: Option<String>,
    /// The text, newlines included.
    pub text: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test(status: TestStatus) -> TestReport {
        TestReport {
            ancestors: vec!["suite".to_owned()],
            title: "case".to_owned(),
            status,
            duration_ms: 0.0,
            failures: Vec::new(),
        }
    }

    fn file(tests: Vec<TestReport>) -> FileReport {
        FileReport {
            path: PathBuf::from("/root/a.test.ts"),
            relative: "a.test.ts".to_owned(),
            tests,
            errors: Vec::new(),
            unhandled: Vec::new(),
            console: Vec::new(),
            describes: 1,
            start: SystemTime::UNIX_EPOCH,
            duration: Duration::ZERO,
        }
    }

    fn run(files: Vec<FileReport>, name_pattern: bool) -> RunReport {
        RunReport {
            files,
            start: SystemTime::UNIX_EPOCH,
            duration: Duration::ZERO,
            name_pattern,
        }
    }

    #[test]
    fn a_file_with_a_failed_test_fails() {
        let report = file(vec![test(TestStatus::Passed), test(TestStatus::Failed)]);
        assert_eq!(report.status(), FileStatus::Failed);
    }

    #[test]
    fn a_file_error_or_an_unhandled_error_fails_a_file_whose_tests_passed() {
        let mut with_error = file(vec![test(TestStatus::Passed)]);
        with_error.errors.push(FileError {
            kind: FileErrorKind::Suite,
            suite: Vec::new(),
            failure: Failure::new("Error", "afterAll"),
        });
        let mut with_unhandled = file(vec![test(TestStatus::Passed)]);
        with_unhandled.unhandled.push(UnhandledError {
            kind: UnhandledKind::Exception,
            failure: Failure::new("Error", "timer"),
            test: None,
        });
        assert_eq!(with_error.status(), FileStatus::Failed);
        assert_eq!(with_unhandled.status(), FileStatus::Failed);
    }

    #[test]
    fn skipped_and_todo_tests_keep_a_file_passed() {
        let report = file(vec![test(TestStatus::Skipped), test(TestStatus::Todo)]);
        assert_eq!(report.status(), FileStatus::Passed);
        assert_eq!(run(vec![report], false).exit_code(false), 0);
    }

    #[test]
    fn no_file_exits_one_unless_passing_with_no_tests() {
        assert_eq!(run(Vec::new(), false).exit_code(false), 1);
        assert_eq!(run(Vec::new(), false).exit_code(true), 0);
    }

    #[test]
    fn a_name_pattern_that_selects_no_test_exits_one() {
        let skipped = || vec![file(vec![test(TestStatus::Skipped)])];
        assert_eq!(run(skipped(), true).exit_code(false), 1);
        assert_eq!(run(skipped(), true).exit_code(true), 0);
        let passed = vec![file(vec![test(TestStatus::Passed)])];
        assert_eq!(run(passed, true).exit_code(false), 0);
    }

    #[test]
    fn a_failed_file_exits_one() {
        let report = run(vec![file(vec![test(TestStatus::Failed)])], false);
        assert_eq!(report.exit_code(true), 1);
    }
}
