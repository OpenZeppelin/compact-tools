//! The ops the runner's JS reports through, and the per-file state they fill.
//!
//! No op panics: a panic in an op aborts the process. Every op reaches the state through
//! `try_borrow`, and no borrow is held across a JS call or a console write.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use compact_engine::{ConsoleSink, InterruptHandle, Stream};
use deno_core::{Extension, OpState, extension, op2};
use deno_error::JsErrorBox;
use serde::Deserialize;

use crate::mock::op_ct_mock;
use crate::result::{TestStatus, UnhandledKind};

/// The file state, shared by the ops and the console sink on the file's JS thread.
pub(crate) type Shared = Rc<RefCell<FileState>>;

/// What one file's runtime has reported so far.
#[derive(Default)]
pub(crate) struct FileState {
    pub plan: Option<Plan>,
    /// One slot per planned test, by id.
    pub outcomes: Vec<Option<Outcome>>,
    pub suite_errors: Vec<SuiteError>,
    /// Uncaught errors, each with the test running when it arrived.
    pub unhandled: Vec<(ErrorPayload, UnhandledKind, Option<u32>)>,
    pub console: Vec<(Stream, Option<u32>, String)>,
    /// Ops the runner should never have sent: a second plan, an unknown or repeated id.
    pub violations: Vec<String>,
    /// The test whose body or each-hook is running.
    pub current: Option<u32>,
    /// When the running body or hook started, its timeout, and whether it is a hook.
    pub entered: Option<Entered>,
    /// Arms the deadline the file's worker thread enforces.
    pub watch: Option<Watcher>,
}

/// What a file's JS thread tells the worker thread that watches it.
pub(crate) enum Watch {
    /// The runtime's handle, sent once after it is built.
    Handle(InterruptHandle),
    /// Terminate the runtime at this instant unless re-armed first.
    Arm(Instant),
    /// No deadline.
    Disarm,
}

/// The sending side of a file's watch channel.
pub(crate) struct Watcher {
    pub sender: Sender<Watch>,
    /// The timeout the deadline between tests derives from: the hook timeout.
    pub idle_ms: u32,
}

impl Watcher {
    /// Arms a deadline of `timeout + max(timeout, 1 s)` from now, so a body or hook that
    /// never yields is stopped and one that merely runs late is reported as a timeout.
    pub fn arm(&self, timeout_ms: u32) {
        let timeout = u64::from(timeout_ms);
        let grace = Duration::from_millis(timeout + timeout.max(1_000));
        self.send(Watch::Arm(Instant::now() + grace));
    }

    /// A failed send means the worker is gone; nothing is left to arm.
    pub fn send(&self, watch: Watch) {
        let _ = self.sender.send(watch);
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Entered {
    pub at: Instant,
    pub timeout_ms: u32,
    pub hook: bool,
}

/// Every test of a file, in declaration order; a test's id is its index.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan {
    pub tests: Vec<PlannedTest>,
    pub describes: usize,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlannedTest {
    pub ancestors: Vec<String>,
    pub title: String,
}

impl PlannedTest {
    pub fn full_name(&self) -> String {
        let mut parts = self.ancestors.clone();
        parts.push(self.title.clone());
        parts.join(" > ")
    }
}

/// One finished test.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Outcome {
    pub id: u32,
    pub status: TestStatus,
    pub duration: f64,
    pub failures: Vec<ErrorPayload>,
}

/// A thrown value as the runner serialised it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ErrorPayload {
    pub name: String,
    pub message: String,
    pub stack: Option<String>,
    pub diff: Option<String>,
}

/// A load error or a suite error.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SuiteError {
    pub kind: SuiteErrorKind,
    pub suite: Vec<String>,
    pub error: ErrorPayload,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum SuiteErrorKind {
    Load,
    Suite,
}

impl FileState {
    fn enter(&mut self, test: i32, timeout_ms: u32, hook: bool) {
        self.current = u32::try_from(test).ok();
        self.entered = Some(Entered {
            at: Instant::now(),
            timeout_ms,
            hook,
        });
        if let Some(watch) = &self.watch {
            watch.arm(timeout_ms);
        }
    }

    /// Between bodies and hooks the deadline stays armed, from the hook timeout, so a
    /// timer callback that never yields there is stopped too.
    fn leave(&mut self) -> f64 {
        self.current = None;
        if let Some(watch) = &self.watch {
            watch.arm(watch.idle_ms);
        }
        self.entered
            .take()
            .map_or(0.0, |entered| entered.at.elapsed().as_secs_f64() * 1000.0)
    }

    fn plan(&mut self, plan: Plan) {
        if self.plan.is_some() {
            self.violations
                .push("the runner sent a second plan".to_owned());
            return;
        }
        self.outcomes = vec![None; plan.tests.len()];
        self.plan = Some(plan);
    }

    fn outcome(&mut self, outcome: Outcome) {
        let id = outcome.id;
        match self.outcomes.get_mut(id as usize) {
            None => self.violations.push(format!(
                "the runner reported test {id}, which is not planned"
            )),
            Some(Some(_)) => self
                .violations
                .push(format!("the runner reported test {id} twice")),
            Some(slot) => *slot = Some(outcome),
        }
    }

    fn console(&mut self, stream: Stream, text: &str) {
        let running = self.current;
        if let Some((last_stream, last_running, last)) = self.console.last_mut()
            && *last_stream == stream
            && *last_running == running
        {
            last.push_str(text);
            return;
        }
        self.console.push((stream, running, text.to_owned()));
    }
}

/// Runs `f` on the file state. A state that is missing or already borrowed throws in the
/// calling JS, so a report is never dropped without a trace.
fn with_state<T>(state: &OpState, f: impl FnOnce(&mut FileState) -> T) -> Result<T, JsErrorBox> {
    let busy = || JsErrorBox::generic("compact-test: the file state is unavailable");
    let shared = state.try_borrow::<Shared>().ok_or_else(busy)?;
    let mut file = shared.try_borrow_mut().map_err(|_| busy())?;
    Ok(f(&mut file))
}

#[op2(fast)]
fn op_ct_enter(
    state: &mut OpState,
    test: i32,
    timeout_ms: u32,
    hook: bool,
) -> Result<(), JsErrorBox> {
    with_state(state, |file| file.enter(test, timeout_ms, hook))
}

#[op2(fast)]
fn op_ct_leave(state: &mut OpState) -> Result<f64, JsErrorBox> {
    with_state(state, FileState::leave)
}

#[op2]
fn op_ct_plan(state: &mut OpState, #[serde] plan: Plan) -> Result<(), JsErrorBox> {
    with_state(state, |file| file.plan(plan))
}

#[op2]
fn op_ct_result(state: &mut OpState, #[serde] outcome: Outcome) -> Result<(), JsErrorBox> {
    with_state(state, |file| file.outcome(outcome))
}

#[op2]
fn op_ct_suite_error(state: &mut OpState, #[serde] error: SuiteError) -> Result<(), JsErrorBox> {
    with_state(state, |file| file.suite_errors.push(error))
}

#[op2]
fn op_ct_unhandled(
    state: &mut OpState,
    #[serde] error: ErrorPayload,
    #[string] kind: &str,
) -> Result<(), JsErrorBox> {
    let kind = if kind == "rejection" {
        UnhandledKind::Rejection
    } else {
        UnhandledKind::Exception
    };
    with_state(state, |file| {
        let running = file.current;
        file.unhandled.push((error, kind, running));
    })
}

#[op2]
#[string]
fn op_ct_diff(#[string] expected: &str, #[string] received: &str) -> String {
    line_diff(expected, received)
}

/// `- Expected` against `+ Received`, line by line, with three lines of context around
/// each change and `...` between distant changes.
pub(crate) fn line_diff(expected: &str, received: &str) -> String {
    let diff = similar::TextDiff::from_lines(expected, received);
    let mut out = String::from("- Expected\n+ Received\n\n");
    for (index, group) in diff.grouped_ops(3).iter().enumerate() {
        if index > 0 {
            out.push_str("...\n");
        }
        for op in group {
            for change in diff.iter_changes(op) {
                let sign = match change.tag() {
                    similar::ChangeTag::Delete => '-',
                    similar::ChangeTag::Insert => '+',
                    similar::ChangeTag::Equal => ' ',
                };
                out.push(sign);
                out.push(' ');
                out.push_str(change.value().trim_end_matches('\n'));
                out.push('\n');
            }
        }
    }
    out.truncate(out.trim_end().len());
    out
}

extension!(
    compact_test,
    ops = [
        op_ct_diff,
        op_ct_enter,
        op_ct_leave,
        op_ct_mock,
        op_ct_plan,
        op_ct_result,
        op_ct_suite_error,
        op_ct_unhandled
    ],
    js = [dir "src/js", "ext:compact_test/capture.js" = "capture.js"],
);

/// The runner's ops and the script that publishes them to JS.
pub(crate) fn extension() -> Extension {
    compact_test::init()
}

/// Collects console output into the file state, tagged with the running test.
pub(crate) struct Sink(pub Shared);

impl ConsoleSink for Sink {
    fn write(&mut self, stream: Stream, text: &str) {
        if let Ok(mut file) = self.0.try_borrow_mut() {
            file.console(stream, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(id: u32) -> Outcome {
        Outcome {
            id,
            status: TestStatus::Passed,
            duration: 0.0,
            failures: Vec::new(),
        }
    }

    fn planned(count: usize) -> FileState {
        let mut file = FileState::default();
        file.plan(Plan {
            tests: (0..count)
                .map(|n| PlannedTest {
                    ancestors: Vec::new(),
                    title: n.to_string(),
                })
                .collect(),
            describes: 0,
        });
        file
    }

    #[test]
    fn an_op_on_a_missing_or_busy_state_throws() {
        let mut state = OpState::new(None);
        assert!(with_state(&state, |_| ()).is_err());
        let shared: Shared = Rc::new(RefCell::new(FileState::default()));
        state.put(Rc::clone(&shared));
        let held = shared.borrow_mut();
        assert!(with_state(&state, |_| ()).is_err());
        drop(held);
        assert!(with_state(&state, |_| ()).is_ok());
    }

    #[test]
    fn a_second_plan_an_unknown_id_and_a_repeated_id_are_violations() {
        let mut file = planned(1);
        file.plan(Plan {
            tests: Vec::new(),
            describes: 0,
        });
        file.outcome(outcome(0));
        file.outcome(outcome(0));
        file.outcome(outcome(7));
        assert_eq!(
            file.violations,
            [
                "the runner sent a second plan",
                "the runner reported test 0 twice",
                "the runner reported test 7, which is not planned",
            ]
        );
        assert!(matches!(file.outcomes.first(), Some(Some(_))));
    }

    #[test]
    fn an_outcome_before_the_plan_is_a_violation() {
        let mut file = FileState::default();
        file.outcome(outcome(0));
        assert_eq!(file.violations.len(), 1);
    }

    #[test]
    fn a_line_diff_marks_expected_and_received_lines() {
        let expected = "Object {\n  \"a\": 1,\n  \"b\": 2,\n}";
        let received = "Object {\n  \"a\": 1,\n  \"b\": 3,\n}";
        assert_eq!(
            line_diff(expected, received),
            "- Expected\n+ Received\n\n  Object {\n    \"a\": 1,\n-   \"b\": 2,\n+   \"b\": 3,\n  }"
        );
    }

    #[test]
    fn console_writes_of_one_test_and_stream_merge() {
        let mut file = FileState::default();
        file.console(Stream::Stdout, "a\n");
        file.console(Stream::Stdout, "b\n");
        file.current = Some(0);
        file.console(Stream::Stdout, "c\n");
        file.console(Stream::Stderr, "d\n");
        assert_eq!(
            file.console,
            [
                (Stream::Stdout, None, "a\nb\n".to_owned()),
                (Stream::Stdout, Some(0), "c\n".to_owned()),
                (Stream::Stderr, Some(0), "d\n".to_owned()),
            ]
        );
    }
}
