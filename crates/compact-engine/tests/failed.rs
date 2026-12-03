//! After a script error the runtime either stays usable or is failed: then every later
//! call returns `Failed` at once, runs no JS and prints nothing to the process stderr.

mod support;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use compact_engine::{Console, ConsoleSink, EngineError, Runtime, ScriptErrorKind, Stream};

/// Collects every console line into shared text.
struct Shared(Arc<Mutex<String>>);

impl ConsoleSink for Shared {
    fn write(&mut self, _stream: Stream, text: &str) {
        self.0.lock().unwrap().push_str(text);
    }
}

/// Builds a runtime with `modules` as builtin modules and a shared console, runs `f` on
/// it, and returns what `f` returned and what JS printed.
fn with_console<T: Send + 'static>(
    modules: &'static [(&'static str, &'static str)],
    f: impl FnOnce(&mut Runtime) -> T + Send + 'static,
) -> (T, String) {
    let printed = Arc::new(Mutex::new(String::new()));
    let sink = Shared(Arc::clone(&printed));
    let result = compact_engine::run(move |builder| {
        let mut builder = builder.console(Console::Custom(Box::new(sink)));
        for &(name, source) in modules {
            builder = builder.builtin_module(name, source);
        }
        f(&mut support::build(builder).unwrap())
    })
    .unwrap();
    let printed = printed.lock().unwrap().clone();
    (result, printed)
}

fn uncaught_message(result: Result<(), EngineError>) -> String {
    match result {
        Err(EngineError::Script(error)) if error.kind == ScriptErrorKind::Uncaught => error.message,
        other => panic!("expected an uncaught script error, got {other:?}"),
    }
}

/// Every call that runs JS, after the first error: each must return `Failed` quickly.
fn later_calls(runtime: &mut Runtime) -> Vec<Result<(), EngineError>> {
    vec![
        runtime.run_event_loop(),
        runtime
            .execute_script("later.js", "console.log('later')")
            .map(drop),
        runtime.import("later").map(drop),
        runtime.run_event_loop(),
    ]
}

fn assert_failed(later: &[Result<(), EngineError>]) {
    for result in later {
        assert!(matches!(result, Err(EngineError::Failed)), "{result:?}");
    }
}

/// A throwing microtask with a second one queued behind it, then `after`.
fn microtask_then(after: &str) -> String {
    format!(
        "queueMicrotask(() => {{ throw new Error('in microtask'); }});
         queueMicrotask(() => console.log('second microtask'));
         {after}"
    )
}

/// What main code queues after the throwing microtask, and the error the first call
/// returns: an immediate or a nextTick that throws in the same tick replaces the
/// microtask's error. The timers never come due, so no load on the host can let one run
/// first.
const SHAPES: [(&str, &str); 4] = [
    (
        "setTimeout(() => console.log('timer'), 60_000);",
        "in microtask",
    ),
    (
        "setTimeout(() => { throw new Error('in timer'); }, 60_000);",
        "in microtask",
    ),
    (
        "setImmediate(() => { throw new Error('in immediate'); });",
        "in immediate",
    ),
    (
        "process.nextTick(() => { throw new Error('in nextTick'); });",
        "in nextTick",
    ),
];

/// One shape's expected and actual first error message, the later results and the time
/// the later calls took.
type ShapeRun = (&'static str, String, Vec<Result<(), EngineError>>, Duration);

/// Runs each shape as main code.
fn main_code_shapes() -> Vec<ShapeRun> {
    SHAPES
        .iter()
        .map(|&(after, expected)| {
            let source = microtask_then(after);
            let ((first, later, took), _) = with_console(&[("later", "")], move |runtime| {
                let first = runtime.run_main_code("main", source).map(drop);
                let started = Instant::now();
                let later = later_calls(runtime);
                (first, later, started.elapsed())
            });
            (expected, uncaught_message(first), later, took)
        })
        .collect()
}

#[test]
fn a_throwing_microtask_during_main_evaluation_fails_the_runtime() {
    for (expected, message, later, took) in main_code_shapes() {
        assert_eq!(message, expected);
        assert_failed(&later);
        assert!(took < Duration::from_secs(1), "{expected}: {took:?}");
    }
}

#[test]
fn a_throwing_microtask_after_a_top_level_await_fails_the_runtime() {
    let ((first, later), printed) = with_console(&[("later", "")], |runtime| {
        let first = runtime
            .run_main_code("main", format!("await null; {}", microtask_then("")))
            .map(drop);
        (first, later_calls(runtime))
    });
    assert_eq!(uncaught_message(first), "in microtask");
    assert_failed(&later);
    assert_eq!(printed, "");
}

#[test]
fn a_throwing_microtask_while_importing_fails_the_runtime() {
    const SIDE: &str = "queueMicrotask(() => { throw new Error('in microtask'); });
queueMicrotask(() => console.log('second microtask'));
setTimeout(() => console.log('timer'), 60_000);";
    let ((first, later), printed) = with_console(&[("side", SIDE), ("later", "")], |runtime| {
        let first = runtime.import("side").map(drop);
        (first, later_calls(runtime))
    });
    assert_eq!(uncaught_message(first), "in microtask");
    assert_failed(&later);
    assert_eq!(printed, "");
}

#[test]
fn a_top_level_await_that_never_settles_fails_the_runtime() {
    let ((first, later), _) = with_console(&[("later", "")], |runtime| {
        let first = runtime
            .run_main_code("main", "await new Promise(() => {});")
            .map(drop);
        (first, later_calls(runtime))
    });
    assert_eq!(
        uncaught_message(first),
        "Top-level await promise never resolved"
    );
    assert_failed(&later);
}

#[test]
fn a_thrown_string_with_the_stall_text_leaves_the_runtime_usable() {
    let ((thrown, after), _) = with_console(&[], |runtime| {
        let thrown = runtime
            .run_main_code(
                "main",
                "setTimeout(() => { throw 'Top-level await promise never resolved'; }, 0);",
            )
            .map(drop);
        (thrown, runtime.execute_script("after.js", "1").map(drop))
    });
    assert_eq!(
        uncaught_message(thrown),
        "Top-level await promise never resolved"
    );
    after.unwrap();
}

#[test]
fn a_dynamic_import_whose_top_level_await_never_settles_fails_the_runtime() {
    let ((scheduled, first, later), _) = with_console(
        &[("stalled", "await new Promise(() => {});"), ("later", "")],
        |runtime| {
            let scheduled = runtime
                .execute_script("schedule.js", "import('stalled')")
                .map(drop);
            let first = runtime.run_event_loop();
            (scheduled, first, later_calls(runtime))
        },
    );
    scheduled.unwrap();
    assert_eq!(
        uncaught_message(first),
        "Top-level await promise never resolved"
    );
    assert_failed(&later);
}

#[test]
fn a_failed_runtime_still_reports_a_terminate() {
    let later = compact_engine::run(|builder| {
        let mut runtime = support::build(builder).unwrap();
        runtime
            .run_main_code("main", "await new Promise(() => {});")
            .unwrap_err();
        runtime.interrupt_handle().terminate();
        runtime.run_event_loop()
    })
    .unwrap();
    assert!(matches!(later, Err(EngineError::Terminated)), "{later:?}");
}

#[test]
fn a_throw_in_a_called_export_leaves_the_runtime_usable() {
    let (results, printed) = with_console(&[], |runtime| {
        let module = runtime
            .run_main_code(
                "main",
                format!(
                    "export function throws() {{ throw new Error('sync'); }}
                     export async function rejects() {{ throw new Error('async'); }}
                     export function microtask() {{ {} }}
                     export const ok = () => console.log('ok');",
                    microtask_then("setTimeout(() => console.log('timer'), 5);")
                ),
            )
            .unwrap();
        let sync = runtime.call(&module, "throws", &[]).map(drop);
        let rejected = runtime.call(&module, "rejects", &[]).map(drop);
        let microtask = runtime
            .call(&module, "microtask", &[])
            .map(drop)
            .and_then(|()| runtime.run_event_loop());
        let resumed = runtime.run_event_loop();
        let ok = runtime.call(&module, "ok", &[]).map(drop);
        (sync, rejected, microtask, resumed, ok)
    });
    let (sync, rejected, microtask, resumed, ok) = results;
    assert_eq!(uncaught_message(sync), "sync");
    assert_eq!(uncaught_message(rejected), "async");
    assert_eq!(uncaught_message(microtask), "in microtask");
    resumed.unwrap();
    ok.unwrap();
    // The microtask queued behind the throw is dropped; the timer still runs.
    assert_eq!(printed, "timer\nok\n");
}

#[test]
fn a_throwing_timer_leaves_the_runtime_usable_and_the_loop_resumes() {
    let ((first, resumed, scheduled, again), printed) = with_console(&[], |runtime| {
        let first = runtime
            .run_main_code(
                "main",
                "setTimeout(() => { throw new Error('in timer'); }, 1);
                 setTimeout(() => console.log('later timer'), 20);",
            )
            .map(drop);
        let resumed = runtime.run_event_loop();
        let scheduled = runtime
            .execute_script(
                "again.js",
                "setTimeout(() => { throw new Error('again'); }, 1)",
            )
            .map(drop);
        (first, resumed, scheduled, runtime.run_event_loop())
    });
    assert_eq!(uncaught_message(first), "in timer");
    resumed.unwrap();
    scheduled.unwrap();
    assert_eq!(uncaught_message(again), "again");
    assert_eq!(printed, "later timer\n");
}

#[test]
fn timers_still_fire_after_a_timer_threw_and_the_loop_went_idle() {
    let ((first, idle, scheduled, fired), printed) = with_console(&[], |runtime| {
        let first = runtime
            .run_main_code(
                "main",
                "setTimeout(() => { throw new Error('in timer'); }, 1);",
            )
            .map(drop);
        let idle = runtime.run_event_loop();
        let scheduled = runtime
            .execute_script(
                "again.js",
                "setTimeout(() => console.log('same delay'), 1);
                 setTimeout(() => console.log('other delay'), 5);",
            )
            .map(drop);
        (first, idle, scheduled, runtime.run_event_loop())
    });
    assert_eq!(uncaught_message(first), "in timer");
    idle.unwrap();
    scheduled.unwrap();
    fired.unwrap();
    assert_eq!(printed, "same delay\nother delay\n");
}

#[test]
fn a_throwing_interval_keeps_firing() {
    let ((first, resumed), printed) = with_console(&[], |runtime| {
        let first = runtime
            .run_main_code(
                "main",
                "let ticks = 0;
                 const interval = setInterval(() => {
                   ticks += 1;
                   console.log(`tick ${ticks}`);
                   if (ticks === 2) throw new Error('in interval');
                   if (ticks === 4) clearInterval(interval);
                 }, 1);",
            )
            .map(drop);
        (first, runtime.run_event_loop())
    });
    assert_eq!(uncaught_message(first), "in interval");
    resumed.unwrap();
    assert_eq!(printed, "tick 1\ntick 2\ntick 3\ntick 4\n");
}

#[test]
fn a_module_that_throws_at_top_level_reports_uncaught_on_every_import() {
    let (results, _) = with_console(&[("throws", "throw new Error('at load');")], |runtime| {
        let first = runtime.import("throws").map(drop);
        let second = runtime.import("throws").map(drop);
        let usable = runtime.execute_script("x.js", "1").map(drop);
        (first, second, usable)
    });
    let (first, second, usable) = results;
    assert_eq!(uncaught_message(first), "at load");
    assert_eq!(uncaught_message(second), "at load");
    usable.unwrap();
}

/// The child half of `a_failed_runtime_prints_nothing_to_stderr`: drives every failing
/// shape, so the parent can read the process stderr.
#[test]
#[ignore = "run by a_failed_runtime_prints_nothing_to_stderr in a child process"]
fn failing_shapes_child() {
    for (_, _, later, _) in main_code_shapes() {
        assert_failed(&later);
    }
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test re-runs its own binary to read the process stderr"
)]
fn a_failed_runtime_prints_nothing_to_stderr() {
    let binary = std::env::args_os().next().unwrap();
    let output = std::process::Command::new(binary)
        .args([
            "failing_shapes_child",
            "--exact",
            "--ignored",
            "--nocapture",
            "--quiet",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    // A filter that matches nothing also exits 0.
    assert!(
        String::from_utf8_lossy(&output.stdout).contains(" 1 passed;"),
        "{output:?}"
    );
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
}
