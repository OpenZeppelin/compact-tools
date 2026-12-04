//! The terminal reporter: one line per test as each file finishes, then the failures and
//! a summary.
//!
//! A write that fails (a closed pipe) stops all later output and changes nothing else.

use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anstyle::{AnsiColor, Style};
use compact_engine::Stream;

use crate::result::{FileReport, FileStatus, RunReport, TestStatus, UnhandledKind};
use crate::{Failure, Listener};

const RULE: &str = "\u{23af}\u{23af}\u{23af}\u{23af}\u{23af}\u{23af}\u{23af}";

/// Writes the default report to `out`.
pub struct DefaultReporter<W: Write> {
    out: W,
    color: bool,
    closed: bool,
}

impl<W: Write> DefaultReporter<W> {
    /// A reporter on `out`, with ANSI colours when `color`.
    pub fn new(out: W, color: bool) -> Self {
        Self {
            out,
            color,
            closed: false,
        }
    }

    /// The writer back.
    pub fn into_inner(self) -> W {
        self.out
    }

    /// The failures, unhandled errors and counts of the whole run.
    pub fn summary(&mut self, report: &RunReport) {
        let mut text = String::new();
        self.failed_suites(&mut text, report);
        self.failed_tests(&mut text, report);
        self.unhandled(&mut text, report);
        self.counts(&mut text, report);
        self.write(&text);
    }

    fn write(&mut self, text: &str) {
        if self.closed {
            return;
        }
        if self
            .out
            .write_all(text.as_bytes())
            .and_then(|()| self.out.flush())
            .is_err()
        {
            self.closed = true;
        }
    }

    fn paint(&self, color: AnsiColor, text: &str) -> String {
        self.styled(Style::new().fg_color(Some(color.into())), text)
    }

    fn styled(&self, style: Style, text: &str) -> String {
        if self.color {
            format!("{}{text}{}", style.render(), style.render_reset())
        } else {
            text.to_owned()
        }
    }

    fn heading(&self, text: &mut String, title: &str) {
        let line = format!("{RULE} {title} {RULE}");
        let _ = write!(text, "\n{}\n", self.paint(AnsiColor::Red, &line));
    }

    fn failure(&self, text: &mut String, failure: &Failure) {
        let _ = writeln!(text, "{}", self.paint(AnsiColor::Red, &failure.headline()));
        if let Some(diff) = &failure.diff {
            let _ = writeln!(text, "\n{diff}");
        }
        if let Some(frame) = failure
            .stack
            .as_deref()
            .and_then(|stack| stack.lines().next())
        {
            let location = frame.strip_prefix("at ").unwrap_or(frame);
            let _ = writeln!(
                text,
                " {} {location}",
                self.paint(AnsiColor::Cyan, "\u{276f}")
            );
        }
    }

    fn failed_suites(&self, text: &mut String, report: &RunReport) {
        let errors: Vec<_> = report
            .files
            .iter()
            .flat_map(|file| file.errors.iter().map(move |error| (file, error)))
            .collect();
        if errors.is_empty() {
            return;
        }
        self.heading(text, &format!("Failed Suites {}", errors.len()));
        for (file, error) in errors {
            let mut name = file.relative.clone();
            for suite in &error.suite {
                let _ = write!(name, " > {suite}");
            }
            let _ = writeln!(text, "\n {} {name}", self.fail_badge());
            self.failure(text, &error.failure);
        }
    }

    fn failed_tests(&self, text: &mut String, report: &RunReport) {
        let failed: Vec<_> = report
            .files
            .iter()
            .flat_map(|file| file.tests.iter().map(move |test| (file, test)))
            .filter(|(_, test)| test.status == TestStatus::Failed)
            .collect();
        if failed.is_empty() {
            return;
        }
        self.heading(text, &format!("Failed Tests {}", failed.len()));
        for (file, test) in failed {
            let _ = writeln!(
                text,
                "\n {} {} > {}",
                self.fail_badge(),
                file.relative,
                test.full_name()
            );
            for failure in &test.failures {
                self.failure(text, failure);
            }
        }
    }

    fn unhandled(&self, text: &mut String, report: &RunReport) {
        let errors: Vec<_> = report
            .files
            .iter()
            .flat_map(|file| file.unhandled.iter().map(move |error| (file, error)))
            .collect();
        if errors.is_empty() {
            return;
        }
        self.heading(text, &format!("Unhandled Errors {}", errors.len()));
        for (file, error) in errors {
            let kind = match error.kind {
                UnhandledKind::Exception => "Uncaught Exception",
                UnhandledKind::Rejection => "Unhandled Rejection",
            };
            let _ = write!(text, "\n{kind}: ");
            self.failure(text, &error.failure);
            match &error.test {
                Some(name) => {
                    let _ = writeln!(text, "This error was raised during \"{name}\".");
                }
                None => {
                    let _ = writeln!(text, "This error originated in \"{}\".", file.relative);
                }
            }
        }
    }

    fn counts(&self, text: &mut String, report: &RunReport) {
        let failed_files = report
            .files
            .iter()
            .filter(|file| file.status() == FileStatus::Failed)
            .count();
        let skipped_files = report
            .files
            .iter()
            .filter(|file| file.status() == FileStatus::Passed && !ran(file))
            .count();
        let files = [
            (failed_files, "failed", AnsiColor::Red),
            (
                report.files.len() - failed_files - skipped_files,
                "passed",
                AnsiColor::Green,
            ),
            (skipped_files, "skipped", AnsiColor::Yellow),
        ];
        let counts = report.counts();
        let tests = [
            (counts.failed, "failed", AnsiColor::Red),
            (counts.passed, "passed", AnsiColor::Green),
            (counts.skipped, "skipped", AnsiColor::Yellow),
            (counts.todo, "todo", AnsiColor::Magenta),
        ];
        let unhandled: usize = report.files.iter().map(|file| file.unhandled.len()).sum();
        let _ = writeln!(text);
        let _ = writeln!(
            text,
            " Test Files  {} ({})",
            self.parts(&files),
            report.files.len()
        );
        let _ = writeln!(
            text,
            "      Tests  {} ({})",
            self.parts(&tests),
            counts.total()
        );
        if unhandled > 0 {
            let noun = if unhandled == 1 { "error" } else { "errors" };
            let errors = self.paint(AnsiColor::Red, &format!("{unhandled} {noun}"));
            let _ = writeln!(text, "     Errors  {errors}");
        }
        let _ = writeln!(text, "   Start at  {}", clock_time(report.start));
        let _ = writeln!(text, "   Duration  {:.2}s", report.duration.as_secs_f64());
    }

    fn parts(&self, parts: &[(usize, &str, AnsiColor)]) -> String {
        let shown: Vec<String> = parts
            .iter()
            .filter(|(count, ..)| *count > 0)
            .map(|(count, label, color)| self.paint(*color, &format!("{count} {label}")))
            .collect();
        if shown.is_empty() {
            "no tests".to_owned()
        } else {
            shown.join(" | ")
        }
    }

    fn fail_badge(&self) -> String {
        let style = Style::new()
            .bg_color(Some(AnsiColor::Red.into()))
            .fg_color(Some(AnsiColor::White.into()));
        self.styled(style, " FAIL ")
    }

    fn file_block(&self, file: &FileReport) -> String {
        let mut text = String::new();
        for chunk in &file.console {
            let stream = match chunk.stream {
                Stream::Stdout => "stdout",
                Stream::Stderr => "stderr",
            };
            let mut source = file.relative.clone();
            if let Some(test) = &chunk.test {
                let _ = write!(source, " > {test}");
            }
            let _ = writeln!(
                text,
                "{}",
                self.styled(Style::new().dimmed(), &format!("{stream} | {source}"))
            );
            text.push_str(&chunk.text);
            if !chunk.text.ends_with('\n') {
                text.push('\n');
            }
        }
        for error in &file.errors {
            let mut name = file.relative.clone();
            for suite in &error.suite {
                let _ = write!(name, " > {suite}");
            }
            let mark = self.paint(AnsiColor::Red, "\u{d7}");
            let _ = writeln!(text, " {mark} {name}");
            let first = error.failure.headline();
            let first = first.lines().next().unwrap_or_default();
            let _ = writeln!(
                text,
                "   {}",
                self.paint(AnsiColor::Red, &format!("\u{2192} {first}"))
            );
        }
        for test in &file.tests {
            let (mark, color) = match test.status {
                TestStatus::Passed => ("\u{2713}", AnsiColor::Green),
                TestStatus::Failed => ("\u{d7}", AnsiColor::Red),
                TestStatus::Skipped => ("\u{2193}", AnsiColor::Yellow),
                TestStatus::Todo => ("\u{25a1}", AnsiColor::Magenta),
            };
            let _ = write!(
                text,
                " {} {} > {}",
                self.paint(color, mark),
                file.relative,
                test.full_name()
            );
            if matches!(test.status, TestStatus::Passed | TestStatus::Failed) {
                let ms = format!(" {}ms", test.duration_ms.round());
                let _ = write!(text, "{}", self.styled(Style::new().dimmed(), &ms));
            }
            text.push('\n');
            if let Some(failure) = test.failures.first() {
                let message = failure.message.lines().next().unwrap_or_default();
                let _ = writeln!(
                    text,
                    "   {}",
                    self.paint(AnsiColor::Red, &format!("\u{2192} {message}"))
                );
            }
        }
        text
    }
}

impl<W: Write> Listener for DefaultReporter<W> {
    fn started(&mut self, root: &Path) {
        let badge = self.styled(
            Style::new()
                .bg_color(Some(AnsiColor::Cyan.into()))
                .fg_color(Some(AnsiColor::Black.into())),
            " RUN ",
        );
        let version = env!("CARGO_PKG_VERSION");
        self.write(&format!(
            "\n{badge} compact-test {version}  {}\n\n",
            root.display()
        ));
    }

    fn file_done(&mut self, file: &FileReport) {
        let block = self.file_block(file);
        self.write(&block);
    }
}

/// Whether a test of `file` ran: a file where every test was skipped or todo is counted
/// as skipped, as vitest counts it.
fn ran(file: &FileReport) -> bool {
    file.tests
        .iter()
        .any(|test| matches!(test.status, TestStatus::Passed | TestStatus::Failed))
}

/// `HH:MM:SS` in UTC.
fn clock_time(time: SystemTime) -> String {
    let seconds = time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) % 86_400;
    format!(
        "{:02}:{:02}:{:02} UTC",
        seconds / 3_600,
        seconds / 60 % 60,
        seconds % 60
    )
}
