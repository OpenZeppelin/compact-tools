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

use crate::file::frame_location;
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
        for frame in shown_frames(failure.stack.as_deref().unwrap_or_default()) {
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

/// The most frames printed for one error.
const SHOWN_FRAMES: usize = 5;

/// The frames printed for a cleaned stack: from the top down to the first project frame.
/// When that frame is past the limit, it replaces the last frame shown, so the spec's
/// line stays in view.
fn shown_frames(stack: &str) -> Vec<&str> {
    let frames: Vec<&str> = stack.lines().collect();
    match frames.iter().position(|frame| is_project_frame(frame)) {
        Some(index) if index < SHOWN_FRAMES => frames[..=index].to_vec(),
        Some(index) => {
            let mut shown = frames[..SHOWN_FRAMES - 1].to_vec();
            shown.push(frames[index]);
            shown
        }
        None => frames.into_iter().take(SHOWN_FRAMES).collect(),
    }
}

/// Whether a frame points into a project file: a root-relative path (no URL scheme)
/// outside `node_modules`.
fn is_project_frame(frame: &str) -> bool {
    let mut parts = frame_location(frame).rsplitn(3, ':');
    let (Some(column), Some(line), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    is_number(column)
        && is_number(line)
        && !path.contains(':')
        && !path.starts_with('<')
        && !path.split('/').any(|segment| segment == "node_modules")
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn library_frames(count: usize) -> Vec<String> {
        (1..=count)
            .map(|line| format!("at f{line} (engine:lib/a.ts:{line}:1)"))
            .collect()
    }

    #[test]
    fn a_project_frame_is_a_root_relative_path_outside_node_modules() {
        for frame in ["at a.test.ts:4:5", "at helper (test/util.ts:1:2)"] {
            assert!(is_project_frame(frame), "{frame}");
        }
        for frame in [
            "at engine:lib/a.ts:1:2",
            "at f (file:///elsewhere/a.ts:1:2)",
            "at f (node_modules/pkg/index.js:1:2)",
            "at f (packages/x/node_modules/pkg/index.js:1:2)",
            "at new Promise (<anonymous>)",
            "at f (native)",
        ] {
            assert!(!is_project_frame(frame), "{frame}");
        }
    }

    #[test]
    fn the_frames_stop_at_the_first_project_frame_and_number_at_most_five() {
        let mut frames = library_frames(2);
        frames.extend(["at s.test.ts:3:1".to_owned(), "at s.test.ts:9:1".to_owned()]);
        assert_eq!(
            shown_frames(&frames.join("\n")),
            [frames[0].as_str(), &frames[1], "at s.test.ts:3:1"]
        );

        let frames = library_frames(7);
        assert_eq!(shown_frames(&frames.join("\n")), frames[..5]);

        let mut frames = library_frames(6);
        frames.push("at s.test.ts:3:1".to_owned());
        assert_eq!(
            shown_frames(&frames.join("\n")),
            [
                &frames[0],
                &frames[1],
                &frames[2],
                &frames[3],
                "at s.test.ts:3:1"
            ]
        );

        assert!(shown_frames("").is_empty());
    }
}
