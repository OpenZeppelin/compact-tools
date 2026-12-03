//! JS threads and runtime lifecycle: many runtimes on many threads, panics, drop.

mod support;

use std::thread;
use std::time::{Duration, Instant};

use compact_engine::{EngineError, Runtime};
use serde_json::json;

/// A module exporting `add(i32, i32) -> i32`.
const ADD_WASM: &str = "[0,97,115,109,1,0,0,0,1,7,1,96,2,127,127,1,127,3,2,1,0,7,7,1,3,97,100,100,0,0,10,9,1,7,0,32,0,32,1,106,11]";

/// JIT-hot loop, a wasm instance, 200k allocations and a 2 ms timer, as one runtime does
/// under a spec run.
fn workload(runtime: &mut Runtime) -> Result<serde_json::Value, EngineError> {
    let setup = format!(
        "const add = new WebAssembly.Instance(new WebAssembly.Module(new Uint8Array({ADD_WASM}))).exports.add;
         let sum = 0;
         for (let i = 0; i < 100000; i++) sum = add(sum, i & 7);
         const objects = [];
         for (let i = 0; i < 200000; i++) objects.push({{ i }});
         globalThis.fired = false;
         testTimeout(() => {{ globalThis.fired = true; }}, 2);
         [sum, objects.length]"
    );
    let value = support::eval_json(runtime, &setup)?;
    runtime.run_event_loop()?;
    let fired = support::eval_json(runtime, "globalThis.fired")?;
    Ok(json!([value, fired]))
}

const WORKLOAD_RESULT: &str = "[[350000,200000],true]";

fn one_runtime() -> serde_json::Value {
    support::with_runtime(workload).unwrap()
}

macro_rules! libtest_threads {
    ($($name:ident),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                for _ in 0..5 {
                    assert_eq!(one_runtime().to_string(), WORKLOAD_RESULT);
                }
            }
        )*
    };
}

/// libtest runs these on its own worker threads, with no main-thread hook.
mod runtimes_on_libtest_threads_all_complete {
    use super::*;

    libtest_threads!(
        thread_01, thread_02, thread_03, thread_04, thread_05, thread_06, thread_07, thread_08,
        thread_09, thread_10, thread_11, thread_12, thread_13, thread_14, thread_15, thread_16,
    );
}

#[test]
fn runtimes_from_many_plain_threads_all_complete() {
    let callers: Vec<_> = (0..8)
        .map(|_| thread::spawn(|| (0..10).map(|_| one_runtime()).collect::<Vec<_>>()))
        .collect();
    for caller in callers {
        let results = caller.join().unwrap();
        assert_eq!(results.len(), 10);
        for result in results {
            assert_eq!(result.to_string(), WORKLOAD_RESULT);
        }
    }
}

#[test]
fn a_closure_panic_is_reported_and_the_next_spawn_works() {
    let error = compact_engine::run(|builder| {
        let _runtime = support::build(builder).unwrap();
        panic!("closure panicked while holding a runtime");
    })
    .unwrap_err();
    assert!(
        matches!(&error, EngineError::Panicked { message } if message == "closure panicked while holding a runtime"),
        "{error:?}"
    );
    assert_eq!(one_runtime().to_string(), WORKLOAD_RESULT);
}

#[test]
fn a_thread_name_with_a_nul_byte_is_refused_and_the_next_spawn_works() {
    let error = compact_engine::spawn("a\0b", |_| ()).map(drop).unwrap_err();
    assert!(
        matches!(&error, EngineError::Spawn(io) if io.kind() == std::io::ErrorKind::InvalidInput),
        "{error:?}"
    );
    assert_eq!(one_runtime().to_string(), WORKLOAD_RESULT);
}

#[test]
fn a_closure_panic_with_a_non_string_payload_is_reported() {
    let error = compact_engine::run(|builder| {
        let _runtime = support::build(builder).unwrap();
        std::panic::panic_any(42_u32);
    })
    .unwrap_err();
    assert!(
        matches!(&error, EngineError::Panicked { message } if message == "a panic payload that is not a string"),
        "{error:?}"
    );
}

#[test]
fn a_runtime_dropped_with_a_pending_timer_ends_its_thread() {
    let started = Instant::now();
    support::with_runtime(|runtime| {
        support::eval_json(runtime, "testTimeout(() => {}, 10000); 1").map(drop)
    })
    .unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
}

fn which(conditions: &'static [&'static str]) -> compact_engine::JsThread<serde_json::Value> {
    compact_engine::spawn("engine-test-js", move |builder| {
        let mut runtime = builder
            .project_root(support::fixture("conditions"))
            .conditions(conditions.iter().copied())
            .build()
            .unwrap();
        runtime
            .run_main_code(
                "main",
                "import { which } from '#which'; globalThis.which = which;",
            )
            .unwrap();
        support::eval_json(&mut runtime, "globalThis.which").unwrap()
    })
    .unwrap()
}

#[test]
fn two_runtimes_with_different_conditions_resolve_differently() {
    let custom = which(&["custom"]);
    let default = which(&[]);
    assert_eq!(custom.join().unwrap(), json!("custom"));
    assert_eq!(default.join().unwrap(), json!("default"));
}

#[test]
fn spawn_names_the_js_thread_and_join_returns_the_closure_value() {
    let thread = compact_engine::spawn("engine-test-js", |_builder| {
        thread::current().name().map(str::to_owned)
    })
    .unwrap();
    assert_eq!(thread.join().unwrap().as_deref(), Some("engine-test-js"));
}

#[test]
fn is_finished_turns_true_once_the_closure_returns() {
    let thread = compact_engine::spawn("engine-test-js", |_builder| 7).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !thread.is_finished() && Instant::now() < deadline {
        thread::yield_now();
    }
    assert!(thread.is_finished());
    assert_eq!(thread.join().unwrap(), 7);
}
