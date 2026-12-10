//! `InterruptHandle::terminate` from another thread: the running call returns
//! `Terminated`, no JS runs afterwards, and the runtime still drops cleanly.

mod support;

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use compact_engine::{Arg, Console, ConsoleSink, EngineError, Runtime, Stream};

/// Collects console output, except that the line `spin` tells another thread to call
/// `terminate()`.
struct Terminator {
    printed: Arc<Mutex<String>>,
    spinning: mpsc::Sender<()>,
}

impl ConsoleSink for Terminator {
    fn write(&mut self, _stream: Stream, text: &str) {
        if text == "spin\n" {
            let _ = self.spinning.send(());
        } else {
            self.printed.lock().unwrap().push_str(text);
        }
    }
}

/// Runs `f` on a runtime that another thread terminates once JS prints `spin`. Returns
/// what `f` returned, every later call's error and what JS printed besides `spin`. The
/// module `spinner` spins at its top level.
fn terminated_run<T: Send + 'static>(
    f: impl FnOnce(&mut Runtime) -> Result<T, EngineError> + Send + 'static,
) -> (Result<T, EngineError>, Vec<EngineError>, String) {
    let printed = Arc::new(Mutex::new(String::new()));
    let sink_printed = Arc::clone(&printed);
    let (result, later) = compact_engine::run(move |builder| {
        let (spinning, spun) = mpsc::channel();
        let sink = Terminator {
            printed: sink_printed,
            spinning,
        };
        let builder = builder
            .console(Console::Custom(Box::new(sink)))
            .builtin_module("spinner", format!("{QUEUED}{SPIN}{AFTER}"));
        let mut runtime = support::build(builder)?;
        let handle = runtime.interrupt_handle();
        thread::spawn(move || {
            if spun.recv().is_ok() {
                handle.terminate();
            }
        });
        let result = f(&mut runtime);
        let later = vec![
            runtime
                .execute_script("later.js", "1")
                .map(drop)
                .unwrap_err(),
            runtime.run_event_loop().unwrap_err(),
        ];
        Ok::<_, EngineError>((result, later))
    })
    .unwrap()
    .unwrap();
    let printed = printed.lock().unwrap().clone();
    (result, later, printed)
}

fn assert_terminated<T>(result: &Result<T, EngineError>, later: &[EngineError]) {
    assert!(
        matches!(result, Err(EngineError::Terminated)),
        "{:?}",
        result.as_ref().map(drop)
    );
    for error in later {
        assert!(matches!(error, EngineError::Terminated), "{error:?}");
    }
}

/// Queues a timer, an immediate, a nextTick and a promise job that must never run.
const QUEUED: &str = "setTimeout(() => console.log('timer'), 0);
setImmediate(() => console.log('immediate'));
process.nextTick(() => console.log('nextTick'));
Promise.resolve().then(() => console.log('promise job'));
";

const SPIN: &str = "console.log('spin');
for (;;) {}
";

const AFTER: &str = "console.log('after');
setTimeout(() => console.log('timer after'), 0);
";

#[test]
fn a_spin_at_module_top_level_ends_the_run_and_nothing_runs_after() {
    let (result, later, printed) = terminated_run(|runtime| {
        runtime
            .run_main_code("main", format!("{QUEUED}{SPIN}{AFTER}"))
            .map(drop)
    });
    assert_terminated(&result, &later);
    assert_eq!(printed, "");
}

#[test]
fn a_spin_in_a_dynamically_imported_module_ends_the_run_and_nothing_runs_after() {
    let (result, later, printed) = terminated_run(|runtime| {
        runtime
            .run_main_code(
                "main",
                "try { await import('spinner'); } catch { console.log('caught'); }
                 console.log('after import');",
            )
            .map(drop)
    });
    assert_terminated(&result, &later);
    assert_eq!(printed, "");
}

#[test]
fn a_spin_in_an_awaited_async_function_ends_the_run_and_nothing_runs_after() {
    let (result, later, printed) = terminated_run(|runtime| {
        runtime
            .run_main_code(
                "main",
                format!(
                    "setTimeout(() => console.log('timeout'), 50);
                     await (async () => {{ await null; {QUEUED}{SPIN}{AFTER} }})();
                     console.log('after await');"
                ),
            )
            .map(drop)
    });
    assert_terminated(&result, &later);
    assert_eq!(printed, "");
}

#[test]
fn a_spin_in_a_called_export_ends_the_call_and_nothing_runs_after() {
    let (result, later, printed) = terminated_run(|runtime| {
        let module = runtime.run_main_code(
            "main",
            format!("export async function spin() {{ await null; {QUEUED}{SPIN}{AFTER} }}"),
        )?;
        runtime.call(&module, "spin", &[]).map(drop)
    });
    assert_terminated(&result, &later);
    assert_eq!(printed, "");
}

#[test]
fn a_spin_in_a_called_sync_export_ends_the_call_and_nothing_runs_after() {
    let (result, later, printed) = terminated_run(|runtime| {
        let module = runtime.run_main_code(
            "main",
            format!("export function spin(label) {{ console.log(label); {QUEUED}{SPIN}{AFTER} }}"),
        )?;
        runtime
            .call(&module, "spin", &[Arg::Json("called".into())])
            .map(drop)
    });
    assert_terminated(&result, &later);
    assert_eq!(printed, "called\n");
}

#[test]
fn a_spin_in_a_timer_callback_ends_the_run_and_nothing_runs_after() {
    let (result, later, printed) = terminated_run(|runtime| {
        runtime
            .run_main_code(
                "main",
                format!(
                    "setTimeout(() => {{ {QUEUED}{SPIN}{AFTER} }}, 0);
                     setTimeout(() => console.log('second timer'), 20);"
                ),
            )
            .map(drop)
    });
    assert_terminated(&result, &later);
    assert_eq!(printed, "");
}

#[test]
fn an_endless_interval_ends_the_run_and_never_fires_again() {
    let (result, later, printed) = terminated_run(|runtime| {
        runtime
            .run_main_code(
                "main",
                format!(
                    "let ticks = 0;
                     setInterval(() => {{
                       ticks += 1;
                       if (ticks === 3) {{ {QUEUED}{SPIN} }}
                       console.log(`tick ${{ticks}}`);
                     }}, 1);"
                ),
            )
            .map(drop)
    });
    assert_terminated(&result, &later);
    assert_eq!(printed, "tick 1\ntick 2\n");
}

#[test]
fn a_spin_in_to_json_ends_value_json_with_terminated() {
    let (result, later, printed) = terminated_run(|runtime| {
        let value = runtime.execute_script(
            "value.js",
            "({ toJSON() { console.log('spin'); for (;;) {} } })",
        )?;
        runtime.value_json(&value).map(drop)
    });
    assert_terminated(&result, &later);
    assert_eq!(printed, "");
}

#[test]
fn a_spin_in_a_getter_ends_deserialize_with_terminated() {
    let (result, later, printed) = terminated_run(|runtime| {
        let value = runtime.execute_script(
            "value.js",
            "({ get a() { console.log('spin'); for (;;) {} } })",
        )?;
        runtime.deserialize::<serde_json::Value>(&value).map(drop)
    });
    assert_terminated(&result, &later);
    assert_eq!(printed, "");
}

/// The last element spins, so the outcome does not depend on when the terminate lands.
/// The unit test in `convert.rs` shows the walk itself stops.
#[test]
fn a_terminate_during_a_long_deserialize_walk_ends_it_with_terminated() {
    let (result, later, printed) = terminated_run(|runtime| {
        let value = runtime.execute_script(
            "value.js",
            "const value = new Array(999_990);
             Object.defineProperty(value, 0, {
               get() { console.log('spin'); return 0; }, enumerable: true,
             });
             Object.defineProperty(value, 999_989, {
               get() { for (;;) {} }, enumerable: true,
             });
             value",
        )?;
        runtime.deserialize::<serde_json::Value>(&value).map(drop)
    });
    assert_terminated(&result, &later);
    assert_eq!(printed, "");
}

#[test]
fn a_spin_in_a_promise_job_queued_by_a_timer_ends_the_run() {
    let (result, later, printed) = terminated_run(|runtime| {
        runtime
            .run_main_code(
                "main",
                "setTimeout(() => {
                   Promise.resolve().then(() => { console.log('spin'); for (;;) {} });
                 }, 0);",
            )
            .map(drop)
    });
    assert_terminated(&result, &later);
    assert_eq!(printed, "");
}

#[test]
fn a_terminate_that_lands_while_the_loop_is_parked_wakes_it() {
    let started = Instant::now();
    let result = compact_engine::run(move |builder| {
        let (spinning, spun) = mpsc::channel();
        let sink = Terminator {
            printed: Arc::default(),
            spinning,
        };
        let mut runtime = support::build(builder.console(Console::Custom(Box::new(sink))))?;
        let handle = runtime.interrupt_handle();
        thread::spawn(move || {
            if spun.recv().is_ok() {
                // Long enough for the loop to park on the timer.
                thread::sleep(Duration::from_millis(500));
                handle.terminate();
            }
        });
        Ok::<_, EngineError>(
            runtime
                .run_main_code(
                    "main",
                    "setTimeout(() => console.log('late'), 30_000); console.log('spin');",
                )
                .map(drop),
        )
    })
    .unwrap()
    .unwrap();
    assert!(matches!(result, Err(EngineError::Terminated)), "{result:?}");
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_millis(500), "{elapsed:?}");
    assert!(elapsed < Duration::from_secs(10), "{elapsed:?}");
}

#[test]
fn a_terminate_while_the_loop_waits_on_a_timer_ends_the_run_at_once() {
    let started = Instant::now();
    let (result, later, printed) = terminated_run(|runtime| {
        runtime
            .run_main_code(
                "main",
                "setTimeout(() => console.log('late'), 60_000); console.log('spin');",
            )
            .map(drop)
    });
    assert_terminated(&result, &later);
    assert_eq!(printed, "");
    assert!(started.elapsed() < Duration::from_secs(10));
}

/// Collects every console line into shared text that outlives the runtime.
struct Shared(Arc<Mutex<String>>);

impl ConsoleSink for Shared {
    fn write(&mut self, _stream: Stream, text: &str) {
        self.0.lock().unwrap().push_str(text);
    }
}

/// Queues work on an idle runtime, terminates it from another thread if `terminate`, then
/// drives the loop and drops the runtime. Returns the loop's result and every line JS
/// printed, drop included.
fn idle_runtime_with_work_queued(terminate: bool) -> (Result<(), EngineError>, String) {
    let printed = Arc::new(Mutex::new(String::new()));
    let sink = Shared(Arc::clone(&printed));
    let result = compact_engine::run(move |builder| {
        let mut runtime = support::build(builder.console(Console::Custom(Box::new(sink))))?;
        runtime.execute_script(
            "queue.js",
            format!(
                "{QUEUED}const interval = setInterval(() => {{
                   console.log('interval');
                   clearInterval(interval);
                 }}, 1);
                 globalThis.registry = new FinalizationRegistry(() => console.log('finalized'));
                 registry.register({{}}, 'held');"
            ),
        )?;
        if terminate {
            let handle = runtime.interrupt_handle();
            thread::spawn(move || handle.terminate()).join().unwrap();
        }
        let result = runtime.run_event_loop();
        drop(runtime);
        Ok::<_, EngineError>(result)
    })
    .unwrap()
    .unwrap();
    let printed = printed.lock().unwrap().clone();
    (result, printed)
}

#[test]
fn a_runtime_terminated_while_idle_runs_no_queued_work_and_drops() {
    let (result, printed) = idle_runtime_with_work_queued(true);
    assert!(matches!(result, Err(EngineError::Terminated)), "{result:?}");
    assert_eq!(printed, "");
}

#[test]
fn the_same_queued_work_runs_when_the_runtime_is_not_terminated() {
    let (result, printed) = idle_runtime_with_work_queued(false);
    result.unwrap();
    for line in ["timer", "immediate", "nextTick", "interval"] {
        assert!(printed.contains(line), "{line} missing from {printed:?}");
    }
}
