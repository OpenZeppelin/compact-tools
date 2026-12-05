//! One spec file: its own JS thread and runtime, the collect and run calls, and the
//! assembly of its report.

use std::borrow::Cow;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};

use compact_engine::{Arg, Console, EngineError, Runtime, RuntimeBuilder, Url};

use crate::discover::SpecFile;
use crate::mock::{MockHook, MockTable, Shadowed, SharedMocks};
use crate::ops::{
    self, ErrorPayload, FileState, Outcome, Plan, Shared, Sink, SuiteErrorKind, Watch, Watcher,
};
use crate::result::{
    ConsoleChunk, Failure, FileError, FileErrorKind, FileReport, TestReport, TestStatus,
    UnhandledError, UnhandledKind,
};

/// The runner's built-in modules: specifier and source.
const BUILTINS: &[(&str, &str)] = &[
    ("vitest", include_str!("js/vitest.js")),
    ("compact-test/internal/runner", include_str!("js/runner.js")),
    ("compact-test/internal/expect", include_str!("js/expect.js")),
    ("compact-test/internal/equals", include_str!("js/equals.js")),
    ("compact-test/internal/format", include_str!("js/format.js")),
    ("compact-test/internal/vi", include_str!("js/vi.js")),
];

const BOOT: &str = include_str!("js/boot.js");

/// What every file of a run shares.
pub(crate) struct Context {
    /// The test root: the engine's project root, canonical.
    pub root: PathBuf,
    /// The engine's cwd.
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub ci: bool,
    pub test_timeout: u32,
    pub hook_timeout: u32,
    pub name_pattern: Option<String>,
    pub builtins: Vec<(String, Cow<'static, str>)>,
    /// Canonical directories whose files built-ins serve, with their prefixes.
    pub redirects: Vec<(PathBuf, String)>,
    /// How long loading the spec may take.
    pub collect_deadline: Duration,
    /// Where each file's mock facades go.
    pub temp_dir: PathBuf,
    /// Filled by the hooks when the built-in simulator shadows an installed copy.
    pub shadowed: Option<Shadowed>,
}

/// Runs one spec file on a new JS thread and reports it, watching its deadline from the
/// calling thread until the JS thread ends. Never fails: every error becomes part of the
/// report.
pub(crate) fn run_file(context: &Arc<Context>, spec: &SpecFile) -> FileReport {
    let start = SystemTime::now();
    let clock = Instant::now();
    let thread_context = Arc::clone(context);
    let thread_spec = spec.clone();
    let (sender, receiver) = mpsc::channel();
    let joined = compact_engine::spawn("compact-test", move |builder| {
        on_js_thread(builder, &thread_context, &thread_spec, sender)
    })
    .and_then(|thread| {
        watch(&receiver);
        thread.join()
    });
    let (parts, ending) = joined.unwrap_or_else(|error| {
        let failure = Failure::new("Error", format!("the JS thread failed: {error}"));
        (Parts::default(), Ending::Failed(failure))
    });
    assemble(spec, &context.root, parts, ending, start, clock.elapsed())
}

/// What a file's runtime reported, moved off its JS thread.
#[derive(Debug, Default)]
pub(crate) struct Parts {
    pub plan: Option<Plan>,
    pub outcomes: Vec<Option<Outcome>>,
    pub suite_errors: Vec<ops::SuiteError>,
    pub unhandled: Vec<(ErrorPayload, UnhandledKind, Option<u32>)>,
    pub console: Vec<(compact_engine::Stream, Option<u32>, String)>,
    pub violations: Vec<String>,
}

impl From<FileState> for Parts {
    fn from(state: FileState) -> Self {
        Self {
            plan: state.plan,
            outcomes: state.outcomes,
            suite_errors: state.suite_errors,
            unhandled: state.unhandled,
            console: state.console,
            violations: state.violations,
        }
    }
}

/// How the runtime's last call ended.
#[derive(Debug, PartialEq)]
pub(crate) enum Ending {
    /// `collect` and `run` returned.
    Completed,
    /// The runtime was terminated. `running` is the test that was running, if any.
    Stopped {
        running: Option<Running>,
        collecting: bool,
    },
    /// The event loop went idle with the run's promise pending.
    Unsettled,
    /// The runtime failed.
    Failed(Failure),
}

/// The test whose body or each-hook a stop interrupted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Running {
    pub id: u32,
    pub timeout_ms: u32,
    pub hook: bool,
    /// Time from entering the body or hook to the stop, measured in Rust.
    pub elapsed_ms: f64,
}

/// Terminates the runtime when an armed deadline passes. Returns once the JS thread has
/// dropped its sender, that is, once it is done.
fn watch(receiver: &Receiver<Watch>) {
    let mut handle = None;
    let mut deadline: Option<Instant> = None;
    loop {
        let message = match deadline {
            None => receiver.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => receiver.recv_timeout(at.saturating_duration_since(Instant::now())),
        };
        match message {
            Ok(Watch::Handle(interrupt)) => handle = Some(interrupt),
            Ok(Watch::Arm(at)) => deadline = Some(at),
            Ok(Watch::Disarm) => deadline = None,
            Err(RecvTimeoutError::Timeout) => {
                if let Some(interrupt) = &handle {
                    interrupt.terminate();
                }
                deadline = None;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn on_js_thread(
    builder: RuntimeBuilder,
    context: &Context,
    spec: &SpecFile,
    sender: Sender<Watch>,
) -> (Parts, Ending) {
    let state: Shared = Rc::new(RefCell::new(FileState::default()));
    state.borrow_mut().watch = Some(Watcher {
        sender,
        idle_ms: context.hook_timeout,
    });
    let ending = drive(builder, context, spec, &state);
    let parts = Parts::from(state.take());
    (parts, ending)
}

/// Sends `watch` to the worker. The borrow ends before the next JS call.
fn send(state: &Shared, watch: Watch) {
    if let Some(watcher) = &state.borrow().watch {
        watcher.send(watch);
    }
}

fn drive(builder: RuntimeBuilder, context: &Context, spec: &SpecFile, state: &Shared) -> Ending {
    let mut builder = builder
        .project_root(&context.root)
        .cwd(&context.cwd)
        .env(context.env.iter().cloned())
        .console(Console::Custom(Box::new(Sink(Rc::clone(state)))));
    for (specifier, source) in BUILTINS {
        builder = builder.builtin_module(*specifier, *source);
    }
    for (specifier, source) in &context.builtins {
        builder = builder.builtin_module(specifier.clone(), source.clone());
    }
    let root_url = Url::from_directory_path(&context.root)
        .map(String::from)
        .unwrap_or_default();
    let mocks: SharedMocks = Rc::new(RefCell::new(MockTable::new(
        context.temp_dir.clone(),
        root_url,
    )));
    let built = builder
        .module_hook(MockHook {
            mocks: Rc::clone(&mocks),
            redirects: context.redirects.clone(),
            shadowed: context.shadowed.clone(),
        })
        .extension(ops::extension())
        .build();
    let mut runtime = match built {
        Ok(runtime) => runtime,
        Err(error) => return ending_of(&error, state, true),
    };
    runtime.op_state().borrow_mut().put(Rc::clone(state));
    runtime.op_state().borrow_mut().put(mocks);
    send(state, Watch::Handle(runtime.interrupt_handle()));
    collect_and_run(&mut runtime, context, spec, state)
}

fn collect_and_run(
    runtime: &mut Runtime,
    context: &Context,
    spec: &SpecFile,
    state: &Shared,
) -> Ending {
    let boot = match runtime.run_main_code("engine-main:compact-test", BOOT) {
        Ok(boot) => boot,
        Err(error) => return ending_of(&error, state, true),
    };
    let Ok(url) = Url::from_file_path(&spec.path) else {
        let message = format!("{} is not an absolute path", spec.path.display());
        return Ending::Failed(Failure::new("Error", message));
    };
    let options = serde_json::json!({
        "relative": spec.relative,
        "ci": context.ci,
        "testTimeout": context.test_timeout,
        "hookTimeout": context.hook_timeout,
        "namePattern": context.name_pattern,
    });
    let collect = [Arg::Json(url.as_str().into()), Arg::Json(options)];
    send(state, Watch::Arm(Instant::now() + context.collect_deadline));
    if let Err(error) = runtime.call(&boot, "collect", &collect) {
        return ending_of(&error, state, true);
    }
    // From here every body, hook and the time between them runs under a deadline.
    if let Some(watcher) = &state.borrow().watch {
        watcher.arm(watcher.idle_ms);
    }
    let ending = match runtime.call(&boot, "run", &[]) {
        Ok(_) => Ending::Completed,
        Err(error) => ending_of(&error, state, false),
    };
    send(state, Watch::Disarm);
    ending
}

fn ending_of(error: &EngineError, state: &Shared, collecting: bool) -> Ending {
    match error {
        EngineError::Terminated => {
            let running = state.try_borrow().ok().and_then(|file| {
                let entered = file.entered?;
                Some(Running {
                    id: file.current?,
                    timeout_ms: entered.timeout_ms,
                    hook: entered.hook,
                    elapsed_ms: entered.at.elapsed().as_secs_f64() * 1000.0,
                })
            });
            Ending::Stopped {
                running,
                collecting,
            }
        }
        EngineError::Unsettled => Ending::Unsettled,
        EngineError::Script(script) => Ending::Failed(Failure {
            name: script.name.clone().unwrap_or_else(|| "Error".to_owned()),
            message: script.message.clone(),
            diff: None,
            stack: script.stack.clone(),
        }),
        other => Ending::Failed(Failure::new("Error", other.to_string())),
    }
}

/// Builds the report from what the runtime sent and how it ended. Every planned test
/// appears exactly once, in declaration order: a test with no outcome is `failed` with the
/// reason it never finished.
pub(crate) fn assemble(
    spec: &SpecFile,
    root: &Path,
    parts: Parts,
    ending: Ending,
    start: SystemTime,
    duration: Duration,
) -> FileReport {
    let mut violations = parts.violations;
    // A load error ends collection before the plan; any other completed run sends one.
    let loaded = !parts
        .suite_errors
        .iter()
        .any(|error| error.kind == SuiteErrorKind::Load);
    if parts.plan.is_none() && ending == Ending::Completed && loaded {
        violations.push("the runner sent no plan".to_owned());
    }
    let plan = parts.plan.unwrap_or(Plan {
        tests: Vec::new(),
        describes: 0,
    });
    let assembly = Assembly {
        root_url: Url::from_directory_path(root)
            .map(String::from)
            .unwrap_or_default(),
        names: plan.tests.iter().map(ops::PlannedTest::full_name).collect(),
    };
    let (tests, missing) = assembly.tests(plan.tests, parts.outcomes, &ending);
    let mut errors: Vec<FileError> = parts
        .suite_errors
        .into_iter()
        .map(|error| FileError {
            kind: match error.kind {
                SuiteErrorKind::Load => FileErrorKind::Load,
                SuiteErrorKind::Suite => FileErrorKind::Suite,
            },
            suite: error.suite,
            failure: assembly.failure(error.error),
        })
        .collect();
    errors.extend(violations.into_iter().map(|violation| {
        engine_error(Failure::new("Error", format!("compact-test: {violation}")))
    }));
    errors.extend(assembly.ending_error(ending, missing));
    let unhandled = parts
        .unhandled
        .into_iter()
        .map(|(error, kind, test)| UnhandledError {
            kind,
            failure: assembly.failure(error),
            test: test.and_then(|id| assembly.name(id).map(str::to_owned)),
        })
        .collect();
    let console = parts
        .console
        .into_iter()
        .map(|(stream, test, text)| ConsoleChunk {
            stream,
            test: test.and_then(|id| assembly.name(id).map(str::to_owned)),
            text,
        })
        .collect();
    FileReport {
        path: spec.path.clone(),
        relative: spec.relative.clone(),
        tests,
        errors,
        unhandled,
        console,
        describes: plan.describes,
        start,
        duration,
    }
}

/// What assembling one file's report needs besides the parts themselves.
struct Assembly {
    root_url: String,
    names: Vec<String>,
}

impl Assembly {
    fn name(&self, id: u32) -> Option<&str> {
        self.names.get(id as usize).map(String::as_str)
    }

    fn failure(&self, payload: ErrorPayload) -> Failure {
        Failure {
            name: payload.name,
            message: payload.message,
            diff: payload.diff,
            stack: payload
                .stack
                .and_then(|stack| clean_stack(&stack, &self.root_url)),
        }
    }

    /// Every planned test with its outcome, or failed when it has none; and how many had
    /// none.
    fn tests(
        &self,
        planned: Vec<ops::PlannedTest>,
        outcomes: Vec<Option<Outcome>>,
        ending: &Ending,
    ) -> (Vec<TestReport>, usize) {
        let running = match ending {
            Ending::Stopped { running, .. } => *running,
            _ => None,
        };
        let not_run = match ending {
            Ending::Completed => "the runner reported no outcome".to_owned(),
            Ending::Stopped {
                running: Some(running),
                ..
            } => format!(
                "the file was stopped after \"{}\" timed out",
                self.name(running.id).unwrap_or_default()
            ),
            Ending::Stopped { .. } => "the file was stopped".to_owned(),
            Ending::Unsettled => "the run did not settle".to_owned(),
            Ending::Failed(_) => "the runtime failed".to_owned(),
        };
        let mut missing = 0;
        let mut outcomes = outcomes.into_iter();
        let tests = planned
            .into_iter()
            .enumerate()
            .map(|(index, planned)| {
                let (status, duration_ms, failures) =
                    if let Some(outcome) = outcomes.next().flatten() {
                        let failures: Vec<Failure> = outcome
                            .failures
                            .into_iter()
                            .map(|f| self.failure(f))
                            .collect();
                        let status = if failures.is_empty() {
                            outcome.status
                        } else {
                            TestStatus::Failed
                        };
                        (status, outcome.duration, failures)
                    } else {
                        missing += 1;
                        match running {
                            Some(running) if running.id as usize == index => (
                                TestStatus::Failed,
                                running.elapsed_ms,
                                vec![timed_out(running)],
                            ),
                            _ => {
                                let failure = Failure::new("Error", format!("not run: {not_run}"));
                                (TestStatus::Failed, 0.0, vec![failure])
                            }
                        }
                    };
                TestReport {
                    ancestors: planned.ancestors,
                    title: planned.title,
                    status,
                    duration_ms,
                    failures,
                }
            })
            .collect();
        (tests, missing)
    }

    /// The file error that says how the runtime ended, if it did not end well.
    fn ending_error(&self, ending: Ending, missing: usize) -> Option<FileError> {
        match ending {
            Ending::Completed if missing > 0 => Some(engine_error(Failure::new(
                "Error",
                format!("compact-test: the runner reported no outcome for {missing} planned tests"),
            ))),
            Ending::Completed => None,
            Ending::Stopped {
                running,
                collecting,
            } => {
                let what = match running {
                    Some(running) => format!("\"{}\"", self.name(running.id).unwrap_or_default()),
                    None if collecting => "loading the spec".to_owned(),
                    None => "a hook or a callback between tests".to_owned(),
                };
                let message = format!("compact-test stopped the file: {what} did not yield");
                Some(FileError {
                    kind: FileErrorKind::Stopped,
                    suite: Vec::new(),
                    failure: Failure::new("Error", message),
                })
            }
            Ending::Unsettled => Some(engine_error(Failure::new(
                "Error",
                "the run did not settle: a promise never settled and no timer was pending",
            ))),
            Ending::Failed(mut failure) => {
                failure.stack = failure
                    .stack
                    .and_then(|stack| clean_stack(&stack, &self.root_url));
                Some(engine_error(failure))
            }
        }
    }
}

fn engine_error(failure: Failure) -> FileError {
    FileError {
        kind: FileErrorKind::Engine,
        suite: Vec::new(),
        failure,
    }
}

fn timed_out(running: Running) -> Failure {
    let (name, what) = if running.hook {
        ("HookTimeoutError", "Hook")
    } else {
        ("TestTimeoutError", "Test")
    };
    let timeout = running.timeout_ms;
    Failure::new(
        name,
        format!(
            "{what} timed out in {timeout}ms.\ncompact-test stopped the file: the test did not yield"
        ),
    )
}

/// Module URL prefixes of the runner's own frames: its built-ins, the engine's scripts and
/// the boot module. A frame in any other built-in, the simulator's included, is kept.
const RUNNER_FRAMES: [&str; 5] = [
    "engine:vitest:",
    "engine:compact-test/internal/",
    "compact-engine:",
    "ext:",
    "engine-main:",
];

/// Where a V8 stack line points: inside its trailing parentheses, else after `at `.
pub(crate) fn frame_location(line: &str) -> &str {
    let frame = line.strip_prefix("at ").unwrap_or(line);
    let frame = frame.strip_prefix("async ").unwrap_or(frame);
    frame
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .map_or(frame, |(_, location)| location)
}

/// The frames of a V8 stack, one per line: the header dropped, the runner's own frames
/// removed by module URL, and `file:` URLs under the root shortened to root-relative
/// paths.
pub(crate) fn clean_stack(stack: &str, root_url: &str) -> Option<String> {
    let frames: Vec<String> = stack
        .lines()
        .map(str::trim_start)
        .filter(|line| line.starts_with("at "))
        .filter(|line| {
            let location = frame_location(line);
            !RUNNER_FRAMES
                .iter()
                .any(|prefix| location.starts_with(prefix))
        })
        .map(|line| {
            if root_url.is_empty() {
                line.to_owned()
            } else {
                line.replace(root_url, "")
            }
        })
        .collect();
    (!frames.is_empty()).then(|| frames.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::PlannedTest;

    fn spec() -> SpecFile {
        SpecFile {
            path: PathBuf::from("/root/a.test.ts"),
            relative: "a.test.ts".to_owned(),
        }
    }

    fn parts_with(outcomes: Vec<Option<Outcome>>) -> Parts {
        Parts {
            plan: Some(Plan {
                tests: ["one", "two", "three"]
                    .iter()
                    .map(|title| PlannedTest {
                        ancestors: vec!["suite".to_owned()],
                        title: (*title).to_owned(),
                    })
                    .collect(),
                describes: 1,
            }),
            outcomes,
            ..Parts::default()
        }
    }

    fn passed(id: u32) -> Outcome {
        Outcome {
            id,
            status: TestStatus::Passed,
            duration: 1.0,
            failures: Vec::new(),
        }
    }

    fn build(ending: Ending) -> FileReport {
        assemble(
            &spec(),
            Path::new("/root"),
            parts_with(vec![Some(passed(0)), None, None]),
            ending,
            SystemTime::UNIX_EPOCH,
            Duration::ZERO,
        )
    }

    const RUNNING: Running = Running {
        id: 1,
        timeout_ms: 50,
        hook: false,
        elapsed_ms: 1_050.5,
    };

    #[test]
    fn every_planned_test_is_reported_once_whatever_the_run_returns() {
        let endings = [
            Ending::Completed,
            Ending::Stopped {
                running: Some(RUNNING),
                collecting: false,
            },
            Ending::Stopped {
                running: None,
                collecting: false,
            },
            Ending::Unsettled,
            Ending::Failed(Failure::new("Error", "boom")),
        ];
        for ending in endings {
            let label = format!("{ending:?}");
            let report = build(ending);
            let titles: Vec<&str> = report.tests.iter().map(|t| t.title.as_str()).collect();
            let statuses: Vec<TestStatus> = report.tests.iter().map(|t| t.status).collect();
            assert_eq!(titles, ["one", "two", "three"], "{label}");
            assert_eq!(
                statuses,
                [TestStatus::Passed, TestStatus::Failed, TestStatus::Failed],
                "{label}"
            );
            assert_eq!(report.errors.len(), 1, "{label}");
        }
    }

    #[test]
    fn a_stopped_test_times_out_and_the_rest_are_not_run() {
        let report = build(Ending::Stopped {
            running: Some(RUNNING),
            collecting: false,
        });
        assert_eq!(
            report.tests[1].failures[0].headline(),
            "TestTimeoutError: Test timed out in 50ms.\ncompact-test stopped the file: the test did not yield"
        );
        assert_eq!(
            report.tests[2].failures[0].message,
            "not run: the file was stopped after \"suite > two\" timed out"
        );
        assert_eq!(report.errors[0].kind, FileErrorKind::Stopped);
        let durations: Vec<f64> = report.tests.iter().map(|t| t.duration_ms).collect();
        assert_eq!(durations, [1.0, RUNNING.elapsed_ms, 0.0]);
    }

    #[test]
    fn an_outcome_with_failures_is_failed_whatever_status_it_names() {
        let mut outcome = passed(0);
        outcome.failures.push(ErrorPayload {
            name: "Error".to_owned(),
            message: "x".to_owned(),
            stack: None,
            diff: None,
        });
        let report = assemble(
            &spec(),
            Path::new("/root"),
            parts_with(vec![Some(outcome), Some(passed(1)), Some(passed(2))]),
            Ending::Completed,
            SystemTime::UNIX_EPOCH,
            Duration::ZERO,
        );
        assert_eq!(report.tests[0].status, TestStatus::Failed);
        assert!(report.errors.is_empty());
    }

    #[test]
    fn a_completed_run_that_sent_no_plan_is_an_engine_error() {
        let report = assemble(
            &spec(),
            Path::new("/root"),
            Parts::default(),
            Ending::Completed,
            SystemTime::UNIX_EPOCH,
            Duration::ZERO,
        );
        let errors: Vec<(FileErrorKind, String)> = report
            .errors
            .iter()
            .map(|error| (error.kind, error.failure.message.clone()))
            .collect();
        assert_eq!(
            errors,
            [(
                FileErrorKind::Engine,
                "compact-test: the runner sent no plan".to_owned()
            )]
        );
    }

    #[test]
    fn a_stack_keeps_spec_frames_relative_to_the_root() {
        let stack = "AssertionError: x\n    at check (engine:compact-test/internal/expect:9:3)\n    at file:///root/test/a.test.ts:4:5\n    at ext:core/01_core.js:1:1";
        assert_eq!(
            clean_stack(stack, "file:///root/").as_deref(),
            Some("at test/a.test.ts:4:5")
        );
        assert_eq!(clean_stack("Error: x", "file:///root/"), None);
    }

    #[test]
    fn simulator_frames_stay_in_stacks() {
        let stack = "Error: x\n    \
            at Proxy.call (engine:compact-simulate/internal/factory/composeParts.ts:159:15)\n    \
            at engine:vitest-x:3:1\n    \
            at async run (engine:vitest:12:3)\n    \
            at engine:compact-test/internal/runner:4:2\n    \
            at Buffer.from (compact-engine:js/03_buffer.js:384:14)\n    \
            at new Promise (<anonymous>)\n    \
            at engine-main:compact-test:1:1\n    \
            at file:///root/stack.test.ts:5:3";
        assert_eq!(
            clean_stack(stack, "file:///root/").as_deref(),
            Some(
                "at Proxy.call (engine:compact-simulate/internal/factory/composeParts.ts:159:15)\n\
                 at engine:vitest-x:3:1\n\
                 at new Promise (<anonymous>)\n\
                 at stack.test.ts:5:3"
            )
        );
    }
}
