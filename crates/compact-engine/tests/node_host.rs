//! Globals and builtins against Node: each fixture prints one line per behaviour, and the
//! engine's transcript must equal Node's byte for byte. Rows where the engine differs from
//! Node on purpose are Rust tests here.

mod support;

use std::path::Path;

use compact_engine::{Console, EngineError, Output, Runtime};
use serde_json::{Value, json};

fn node_host<T: Send + 'static>(
    f: impl FnOnce(&mut Runtime) -> Result<T, EngineError> + Send + 'static,
) -> Result<T, EngineError> {
    support::with_fixture("node-host", |builder| builder.console(Console::Capture), f)
}

/// Runs `main` and returns what it printed.
fn transcript(main: &'static str) -> Output {
    node_host(move |runtime| {
        runtime.run_main_module(Path::new(main))?;
        Ok(runtime.take_output())
    })
    .unwrap()
}

fn expected(name: &str) -> String {
    std::fs::read_to_string(support::fixture("node-host").join(name)).unwrap()
}

fn eval(source: &'static str) -> Value {
    node_host(move |runtime| support::eval_json(runtime, source)).unwrap()
}

#[test]
fn globals_match_node() {
    let output = transcript("globals.mjs");
    assert_eq!(output.stderr, "");
    assert_eq!(output.stdout, expected("globals.out"));
}

#[test]
fn absent_web_globals_are_undefined() {
    let value = eval(
        "['fetch', 'navigator', 'AbortController', 'AbortSignal', 'EventTarget', 'Event',
          'URLSearchParams', 'ReadableStream', 'Blob', 'File', 'FormData', 'Headers',
          'Request', 'Response', 'WebSocket', 'MessageChannel', 'BroadcastChannel',
          'CompressionStream', 'URLPattern', 'CustomEvent', 'SubtleCrypto', 'AsyncLocalStorage']
          .filter((name) => typeof globalThis[name] !== 'undefined')",
    );
    assert_eq!(value, json!([]));
}

#[test]
fn crypto_subtle_is_absent() {
    assert_eq!(eval("typeof crypto.subtle"), json!("undefined"));
}

#[test]
fn process_env_is_empty_by_default() {
    assert_eq!(eval("process.env"), json!({}));
}

#[test]
fn process_env_holds_only_the_builder_variables() {
    let env = support::with_fixture(
        "node-host",
        |builder| builder.env([("A", "1"), ("B", "two")]),
        |runtime| support::eval_json(runtime, "process.env"),
    )
    .unwrap();
    assert_eq!(env, json!({ "A": "1", "B": "two" }));
}

#[test]
fn process_cwd_is_the_project_root_by_default() {
    let root = std::fs::canonicalize(support::fixture("node-host")).unwrap();
    assert_eq!(eval("process.cwd()"), json!(root.to_string_lossy()));
}

#[test]
fn process_argv_is_node_the_main_module_and_the_builder_args() {
    let argv = support::with_fixture(
        "node-host",
        |builder| builder.console(Console::Capture).argv(["--flag", "x"]),
        |runtime| {
            runtime.run_main_code("main", "globalThis.argv = process.argv;")?;
            support::eval_json(runtime, "globalThis.argv")
        },
    )
    .unwrap();
    assert_eq!(argv, json!(["node", "engine-main:main", "--flag", "x"]));
}

#[test]
fn process_stdout_is_not_a_tty() {
    assert_eq!(
        eval("[process.stdout.isTTY, process.stderr.isTTY]"),
        json!([false, false])
    );
}

#[test]
fn process_exit_and_exit_code_throw_unavailable() {
    let value = eval(
        "const codes = [];
         for (const run of [() => process.exit(1), () => { process.exitCode = 1; }, () => process.kill(1)]) {
           try { run(); codes.push('no error'); } catch (e) { codes.push(e.code); }
         }
         [codes, typeof process.exit, process.exitCode]",
    );
    assert_eq!(
        value,
        json!([
            [
                "ERR_ENGINE_UNAVAILABLE",
                "ERR_ENGINE_UNAVAILABLE",
                "ERR_ENGINE_UNAVAILABLE"
            ],
            "function",
            null
        ])
    );
}

#[test]
fn process_stderr_write_goes_to_stderr() {
    let output = node_host(|runtime| {
        runtime.execute_script("w.js", "process.stderr.write('to stderr\\n')")?;
        Ok(runtime.take_output())
    })
    .unwrap();
    assert_eq!(
        output,
        Output {
            stdout: String::new(),
            stderr: "to stderr\n".to_owned()
        }
    );
}

#[test]
fn an_uncaught_engine_error_keeps_its_code() {
    let error = node_host(|runtime| {
        runtime
            .execute_script("throws.js", "Buffer.from('a', 'nope')")
            .map(drop)
    })
    .unwrap_err();
    let EngineError::Script(error) = error else {
        panic!("not a script error: {error:?}");
    };
    assert_eq!(error.code.as_deref(), Some("ERR_UNKNOWN_ENCODING"));
}

#[test]
fn shim_functions_reject_wrong_argument_types() {
    let value = eval(
        "[() => new URL(5), () => crypto.getRandomValues(new Float64Array(1)),
          () => new TextDecoder().decode('x'), () => Buffer.from({})]
          .map((run) => { try { run(); return 'no error'; } catch (e) { return e.name; } })",
    );
    assert_eq!(
        value,
        json!(["TypeError", "TypeMismatchError", "TypeError", "TypeError"])
    );
}
