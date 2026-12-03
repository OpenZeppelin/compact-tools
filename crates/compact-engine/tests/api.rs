//! The public API: building, scripts, values, errors and interrupts.

mod support;

use std::thread;
use std::time::{Duration, Instant};

use compact_engine::{EngineError, ScriptErrorKind};
use serde::Deserialize;
use serde_json::json;

fn build_error(root: Option<&str>) -> EngineError {
    let root = root.map(str::to_owned);
    compact_engine::run(move |builder| {
        let builder = match root {
            Some(root) => builder.project_root(root),
            None => builder,
        };
        builder.build().map(drop)
    })
    .unwrap()
    .unwrap_err()
}

#[test]
fn a_relative_project_root_is_refused() {
    assert!(matches!(
        build_error(Some("crates/compact-engine")),
        EngineError::ProjectRoot { .. }
    ));
}

#[test]
fn a_missing_project_root_is_refused() {
    assert_eq!(build_error(None).to_string(), "no project root was set");
}

#[test]
fn execute_script_returns_its_completion_value() {
    let value = support::with_runtime(|runtime| {
        support::eval_json(runtime, "({ a: [1, 'two', null], b: true })")
    })
    .unwrap();
    assert_eq!(value, json!({ "a": [1, "two", null], "b": true }));
}

#[test]
fn value_json_maps_undefined_to_null_and_refuses_a_bigint() {
    let (undefined, bigint) = support::with_runtime(|runtime| {
        let undefined = support::eval_json(runtime, "undefined")?;
        let bigint = support::eval_json(runtime, "1n").unwrap_err();
        Ok((undefined, bigint.to_string()))
    })
    .unwrap();
    assert_eq!(undefined, serde_json::Value::Null);
    assert!(
        bigint.starts_with("cannot convert a JS value: TypeError"),
        "{bigint}"
    );
}

#[test]
fn value_bytes_copies_a_view_or_an_array_buffer() {
    let (view, buffer) = support::with_runtime(|runtime| {
        let view =
            runtime.execute_script("t.js", "new Uint8Array([1, 2, 3, 4, 5]).subarray(1, 4)")?;
        let buffer = runtime.execute_script("t.js", "new Uint16Array([0x0201]).buffer")?;
        Ok((runtime.value_bytes(&view)?, runtime.value_bytes(&buffer)?))
    })
    .unwrap();
    assert_eq!(view, [2, 3, 4]);
    assert_eq!(buffer, [1, 2]);
}

#[test]
fn value_bytes_refuses_a_value_that_holds_no_bytes() {
    let error = support::with_runtime(|runtime| {
        let value = runtime.execute_script("t.js", "[1, 2]")?;
        Ok(runtime.value_bytes(&value).unwrap_err())
    })
    .unwrap();
    assert!(matches!(error, EngineError::Convert { .. }));
}

#[test]
fn value_string_takes_only_a_string() {
    let (text, error) = support::with_runtime(|runtime| {
        let text = runtime.execute_script("t.js", "'h\\u00e9llo'")?;
        let number = runtime.execute_script("t.js", "42")?;
        Ok((
            runtime.value_string(&text)?,
            runtime.value_string(&number).unwrap_err(),
        ))
    })
    .unwrap();
    assert_eq!(text, "h\u{e9}llo");
    assert!(matches!(error, EngineError::Convert { .. }));
}

#[test]
fn deserialize_reads_a_value_into_a_rust_type() {
    #[derive(Debug, Deserialize, PartialEq)]
    struct Point {
        x: u32,
        label: String,
    }
    let point: Point = support::with_runtime(|runtime| {
        let value = runtime.execute_script("t.js", "({ x: 3, label: 'p' })")?;
        runtime.deserialize(&value)
    })
    .unwrap();
    assert_eq!(
        point,
        Point {
            x: 3,
            label: "p".to_owned()
        }
    );
}

#[test]
fn a_thrown_error_is_an_uncaught_script_error_with_frames() {
    let error = support::with_runtime(|runtime| {
        Ok(runtime
            .execute_script(
                "boom.js",
                "\nfunction boom() { throw new TypeError('bad'); }\nboom();",
            )
            .unwrap_err())
    })
    .unwrap();
    let EngineError::Script(error) = error else {
        panic!("{error:?}");
    };
    assert_eq!(error.kind, ScriptErrorKind::Uncaught);
    assert_eq!(error.name.as_deref(), Some("TypeError"));
    assert_eq!(error.message, "bad");
    assert_eq!(error.to_string(), "uncaught: TypeError: bad");
    let frame = &error.frames[0];
    assert_eq!(frame.url.as_deref(), Some("boom.js"));
    assert_eq!((frame.line, frame.column), (Some(2), Some(25)));
    assert_eq!(frame.function.as_deref(), Some("boom"));
}

#[test]
fn throwing_a_non_error_value_maps_to_a_script_error() {
    let errors = support::with_runtime(|runtime| {
        let mut errors = Vec::new();
        for source in [
            "throw 42;",
            "throw null;",
            "throw { get message() { throw new Error('getter'); } };",
            "const e = new Error('x'); Object.defineProperty(e, 'stack', { get() { throw new Error('stack getter'); } }); throw e;",
        ] {
            match runtime.execute_script("t.js", source) {
                Err(EngineError::Script(error)) => errors.push((error.name, error.message)),
                other => panic!("{source}: {:?}", other.map(drop)),
            }
        }
        Ok(errors)
    })
    .unwrap();
    assert_eq!(errors[0], (None, "42".to_owned()));
    assert_eq!(errors[1], (None, "null".to_owned()));
    assert_eq!(errors[2].0, None);
    assert_eq!(errors[3].1, "x");
}

#[test]
fn an_unhandled_rejection_from_a_script_surfaces_on_the_next_loop_drive() {
    let error = support::with_runtime(|runtime| {
        support::eval_json(runtime, "Promise.reject(new Error('late')); 1")?;
        Ok(runtime.run_event_loop().unwrap_err())
    })
    .unwrap();
    let EngineError::Script(error) = error else {
        panic!("{error:?}");
    };
    assert_eq!(error.kind, ScriptErrorKind::Uncaught);
    assert_eq!(error.headline(), "Error: late");
}

fn terminate_after(runtime: &compact_engine::Runtime, delay: Duration) {
    let handle = runtime.interrupt_handle();
    thread::spawn(move || {
        thread::sleep(delay);
        handle.terminate();
    });
}

#[test]
fn an_infinite_loop_is_stopped_by_the_interrupt_handle() {
    let started = Instant::now();
    let error = support::with_runtime(|runtime| {
        terminate_after(runtime, Duration::from_millis(200));
        Ok(runtime
            .execute_script("t.js", "while (true) {}")
            .unwrap_err())
    })
    .unwrap();
    assert!(matches!(error, EngineError::Terminated), "{error:?}");
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn an_endless_interval_is_stopped_by_the_interrupt_handle() {
    let error = support::with_runtime(|runtime| {
        support::eval_json(runtime, "testInterval(() => {}, 5); 1")?;
        terminate_after(runtime, Duration::from_millis(200));
        Ok(runtime.run_event_loop().unwrap_err())
    })
    .unwrap();
    assert!(matches!(error, EngineError::Terminated), "{error:?}");
}

#[test]
fn a_terminated_runtime_refuses_later_calls() {
    let errors = support::with_runtime(|runtime| {
        let value = runtime.execute_script("t.js", "1")?;
        runtime.interrupt_handle().terminate();
        Ok([
            runtime.execute_script("t.js", "2").map(drop).unwrap_err(),
            runtime.value_json(&value).map(drop).unwrap_err(),
            runtime.run_event_loop().unwrap_err(),
        ])
    })
    .unwrap();
    for error in errors {
        assert!(matches!(error, EngineError::Terminated), "{error:?}");
    }
}

#[test]
fn a_js_value_dropped_after_its_runtime_is_harmless() {
    compact_engine::run(|builder| {
        let mut runtime = support::build(builder).unwrap();
        let value = runtime.execute_script("t.js", "({ kept: true })").unwrap();
        drop(runtime);
        drop(value);
    })
    .unwrap();
}
