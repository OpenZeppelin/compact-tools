//! The public API: building, scripts, values, errors, interrupts, the console and the
//! sealed global scope.

mod support;

use std::cell::RefCell;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use compact_engine::deno_core::extension;
use compact_engine::{Arg, Console, ConsoleSink, EngineError, Output, ScriptErrorKind, Stream};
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
fn is_node_builtin_follows_node_s_prefix_rules() {
    for specifier in ["fs", "node:fs", "fs/promises", "node:test"] {
        assert!(compact_engine::is_node_builtin(specifier), "{specifier}");
    }
    for specifier in ["test", "node:nope", "fs-extra", "@scope/fs", ""] {
        assert!(!compact_engine::is_node_builtin(specifier), "{specifier}");
    }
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
fn with_js_runtime_runs_js_that_creates_a_timer() {
    let (value, after_terminate) = support::with_runtime(|runtime| {
        let value = runtime.with_js_runtime(|js| {
            js.execute_script("t.js", "setTimeout(() => {}, 1); 1")
                .is_ok()
        })?;
        runtime.run_event_loop()?;
        runtime.interrupt_handle().terminate();
        Ok((value, runtime.with_js_runtime(|_| ()).unwrap_err()))
    })
    .unwrap();
    assert!(value);
    assert!(
        matches!(after_terminate, EngineError::Terminated),
        "{after_terminate:?}"
    );
}

const TIMER_ORDER_MAIN: &str = "
    export async function order() {
      const seen = [];
      setTimeout(() => seen.push('earlier timer'), 0);
      await new Promise((resolve) => setImmediate(resolve));
      await new Promise((resolve) => setTimeout(() => { seen.push('later timer'); resolve(); }, 0));
      await new Promise((resolve) => setImmediate(() => { seen.push('immediate'); resolve(); }));
      return seen;
    }
";

#[test]
fn a_zero_ms_timer_set_earlier_fires_before_a_later_one_and_its_immediate() {
    let order = support::with_runtime(|runtime| {
        let main = runtime.run_main_code("main", TIMER_ORDER_MAIN)?;
        let order = runtime.call(&main, "order", &[])?;
        runtime.value_json(&order)
    })
    .unwrap();
    assert_eq!(order, json!(["earlier timer", "later timer", "immediate"]));
}

fn outer_tokio() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn driving_the_loop_inside_another_tokio_runtime_is_refused() {
    let (inside_block_on, inside_enter, script, outside) = compact_engine::run(|builder| {
        let outer = outer_tokio();
        let mut runtime = support::build(builder).unwrap();
        let inside_block_on = outer.block_on(async { runtime.run_event_loop() });
        let (inside_enter, script) = {
            let _guard = outer.enter();
            (
                runtime.run_event_loop(),
                runtime.execute_script("t.js", "1").map(drop),
            )
        };
        (
            inside_block_on,
            inside_enter,
            script,
            runtime.run_event_loop(),
        )
    })
    .unwrap();
    assert!(
        matches!(inside_block_on, Err(EngineError::NestedRuntime)),
        "{inside_block_on:?}"
    );
    assert!(
        matches!(inside_enter, Err(EngineError::NestedRuntime)),
        "{inside_enter:?}"
    );
    script.unwrap();
    outside.unwrap();
}

#[test]
fn a_runtime_built_and_dropped_inside_another_tokio_runtime_does_not_panic() {
    let script = compact_engine::run(|builder| {
        outer_tokio().block_on(async {
            let mut runtime = support::build(builder).unwrap();
            runtime
                .execute_script("t.js", "setTimeout(() => {}, 1); 1")
                .map(drop)
        })
    })
    .unwrap();
    script.unwrap();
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

#[test]
fn a_relative_cwd_is_refused() {
    let error = compact_engine::run(|builder| {
        builder
            .project_root(support::crate_dir())
            .cwd("tests")
            .build()
            .map(drop)
    })
    .unwrap()
    .unwrap_err();
    assert!(
        matches!(error, EngineError::ProjectRoot { .. }),
        "{error:?}"
    );
}

#[test]
fn a_cwd_that_is_not_a_directory_is_refused_and_named() {
    let file = support::crate_dir().join("Cargo.toml");
    let cwd = file.clone();
    let error = compact_engine::run(move |builder| {
        builder
            .project_root(support::crate_dir())
            .cwd(cwd)
            .build()
            .map(drop)
    })
    .unwrap()
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        format!(
            "the project root or cwd {} is not an absolute path to a directory",
            file.display()
        )
    );
}

fn captured(source: &'static str) -> Output {
    compact_engine::run(move |builder| {
        let mut runtime = builder
            .project_root(support::crate_dir())
            .console(Console::Capture)
            .build()?;
        runtime.execute_script("t.js", source)?;
        Ok::<_, EngineError>(runtime.take_output())
    })
    .unwrap()
    .unwrap()
}

#[test]
fn console_capture_splits_stdout_and_stderr() {
    let output = captured(
        "console.log('plain', 1, -0, 2n, [1, 'a'], { b: { c: { d: { e: 1 } } } });
         console.info('info'); console.debug('debug');
         console.warn('warn'); console.error('%s=%d %i %j %o%%', 'n', 4.5, 4.5, { a: 1 }, [1]);",
    );
    assert_eq!(
        output.stdout,
        "plain 1 -0 2n [ 1, 'a' ] { b: { c: { d: [Object] } } }\ninfo\ndebug\n"
    );
    assert_eq!(output.stderr, "warn\nn=4.5 4 {\"a\":1} [ 1 ]%\n");
}

#[test]
fn take_output_empties_the_capture() {
    let (first, second) = compact_engine::run(|builder| {
        let mut runtime = builder
            .project_root(support::crate_dir())
            .console(Console::Capture)
            .build()?;
        runtime.execute_script("t.js", "console.log('once')")?;
        let first = runtime.take_output();
        Ok::<_, EngineError>((first, runtime.take_output()))
    })
    .unwrap()
    .unwrap();
    assert_eq!(first.stdout, "once\n");
    assert_eq!(second, Output::default());
}

#[test]
fn console_trace_writes_to_stderr_with_frames() {
    let output = captured("function where() { console.trace('here'); }\nwhere();");
    assert!(
        output
            .stderr
            .starts_with("Trace: here\n    at where (t.js:1:28)\n"),
        "{}",
        output.stderr
    );
}

struct Lines(Rc<RefCell<Vec<(Stream, String)>>>);

impl ConsoleSink for Lines {
    fn write(&mut self, stream: Stream, text: &str) {
        self.0.borrow_mut().push((stream, text.to_owned()));
    }
}

#[test]
fn a_custom_console_sink_receives_each_write() {
    let lines = compact_engine::run(|builder| {
        let lines = Rc::new(RefCell::new(Vec::new()));
        let mut runtime = builder
            .project_root(support::crate_dir())
            .console(Console::Custom(Box::new(Lines(Rc::clone(&lines)))))
            .build()?;
        runtime.execute_script("t.js", "console.log('out'); console.error('err');")?;
        drop(runtime);
        Ok::<_, EngineError>(lines.take())
    })
    .unwrap()
    .unwrap();
    assert_eq!(
        lines,
        [
            (Stream::Stdout, "out\n".to_owned()),
            (Stream::Stderr, "err\n".to_owned())
        ]
    );
}

struct Panicking;

impl ConsoleSink for Panicking {
    fn write(&mut self, _: Stream, _: &str) {
        panic!("sink panicked");
    }
}

#[test]
fn a_panicking_console_sink_becomes_a_js_error() {
    let (caught, after) = compact_engine::run(|builder| {
        let mut runtime = builder
            .project_root(support::crate_dir())
            .console(Console::Custom(Box::new(Panicking)))
            .build()?;
        let caught = support::eval_json(
            &mut runtime,
            "try { console.log('x'); 'no error' } catch (e) { [e.code, e.message] }",
        )?;
        Ok::<_, EngineError>((caught, support::eval_json(&mut runtime, "1 + 1")?))
    })
    .unwrap()
    .unwrap();
    assert_eq!(
        caught,
        json!([
            "ERR_ENGINE_CALLBACK_PANIC",
            "compact-engine: the console sink panicked: sink panicked"
        ])
    );
    assert_eq!(after, json!(2));
}

/// Borrows the runtime's `OpState` from inside the sink, as a consumer's sink may.
struct BorrowsOpState {
    state: Rc<RefCell<Option<Rc<RefCell<compact_engine::deno_core::OpState>>>>>,
    lines: Rc<RefCell<Vec<String>>>,
}

impl ConsoleSink for BorrowsOpState {
    fn write(&mut self, _: Stream, text: &str) {
        if let Some(state) = self.state.borrow().as_ref() {
            drop(state.borrow_mut());
        }
        self.lines.borrow_mut().push(text.to_owned());
    }
}

#[test]
fn a_console_sink_may_borrow_op_state() {
    let lines = compact_engine::run(|builder| {
        let state = Rc::new(RefCell::new(None));
        let lines = Rc::new(RefCell::new(Vec::new()));
        let mut runtime = builder
            .project_root(support::crate_dir())
            .console(Console::Custom(Box::new(BorrowsOpState {
                state: Rc::clone(&state),
                lines: Rc::clone(&lines),
            })))
            .build()?;
        *state.borrow_mut() = Some(runtime.op_state());
        runtime.execute_script("t.js", "console.log('out'); console.error('err');")?;
        Ok::<_, EngineError>(lines.take())
    })
    .unwrap()
    .unwrap();
    assert_eq!(lines, ["out\n", "err\n"]);
}

#[test]
fn an_aggregate_error_keeps_only_the_outer_error() {
    let error = support::with_runtime(|runtime| {
        Ok(runtime
            .execute_script(
                "t.js",
                "throw new AggregateError([new Error('a'), new Error('b')], 'many');",
            )
            .unwrap_err())
    })
    .unwrap();
    let EngineError::Script(error) = error else {
        panic!("{error:?}");
    };
    assert_eq!(error.headline(), "AggregateError: many");
    assert!(error.cause.is_none());
}

#[test]
fn deno_bootstrap_and_temporal_are_gone_after_build() {
    let value = support::with_runtime(|runtime| {
        support::eval_json(
            runtime,
            "const internal = globalThis[Symbol.for('compact-engine.internal')];
             [typeof Deno, typeof globalThis.__bootstrap, typeof Temporal,
              'ops' in internal, 'core' in internal, Object.isFrozen(internal)]",
        )
    })
    .unwrap();
    assert_eq!(
        value,
        json!(["undefined", "undefined", "undefined", false, false, true])
    );
}

extension!(
    core_probe,
    js = ["ext:core_probe/probe.js" = {
        source = "((core) => { const ops = core.ops; globalThis.testIsCore = (value) => value === core || value === ops; })(Deno.core);"
    }]
);

/// Objects the walk starts from besides `globalThis`: every builtin module namespace,
/// handles, instances, errors from ops, shims and imports, a CommonJS `require`, and the
/// call sites of a shim's frames.
const SEAL_SEEDS: &str = "
    import * as requires from './requires.cjs';
    const seeds = [[globalThis, 'globalThis'], [import.meta, 'import.meta'], [requires, 'requires.cjs']];
    for (const name of NAMES) {
      const specifier = name.startsWith('node:') ? name : `node:${name}`;
      seeds.push([await import(specifier), specifier]);
    }
    const fs = (await import('node:fs')).default;
    const { AsyncLocalStorage } = await import('node:async_hooks');
    const EventEmitter = (await import('node:events')).default;
    const timeout = setTimeout(() => {}, 1e6);
    clearTimeout(timeout);
    const immediate = setImmediate(() => {});
    clearImmediate(immediate);
    const thrown = (run) => { try { run(); } catch (error) { return error; } };
    let sites = [];
    const emitter = new EventEmitter();
    emitter.on('x', () => {
      const previous = Error.prepareStackTrace;
      Error.prepareStackTrace = (_, frames) => frames;
      sites = new Error().stack;
      Error.prepareStackTrace = previous;
    });
    emitter.emit('x');
    seeds.push(
      [timeout, 'timeout'], [immediate, 'immediate'], [emitter, 'emitter'],
      [AsyncLocalStorage.snapshot(), 'snapshot'], [AsyncLocalStorage.bind(() => {}), 'bind'],
      [new AsyncLocalStorage(), 'storage'], [new TextDecoder(), 'decoder'],
      [fs.statSync('.'), 'stats'], [fs.readdirSync('.', { withFileTypes: true })[0], 'dirent'],
      [thrown(() => fs.readFileSync('/nonexistent/compact-engine')), 'op error'],
      [thrown(() => Buffer.from({})), 'shim error'],
      [thrown(() => structuredClone(() => {})), 'clone error'],
      [thrown(() => fs.writeFileSync('x', 'y')), 'inert error'],
      [await import('./nope.mjs').catch((error) => error), 'import error'],
      [requires.require, 'require'],
      ...sites.flatMap((site, index) => [[site, `site ${index}`], [site.getThis(), `site ${index} this`], [site.getFunction(), `site ${index} function`]]),
    );
";

#[test]
fn no_property_path_from_globals_modules_or_handles_reaches_the_ops() {
    let names: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(include_str!("../src/js/node_builtins.json")).unwrap();
    let names = serde_json::Value::from(names.keys().cloned().collect::<Vec<_>>());
    let source = format!(
        "const NAMES = {names};
         const isCore = globalThis.testIsCore;
         delete globalThis.testIsCore;
         {SEAL_SEEDS}
         globalThis.report = walk(seeds);
         function walk(seeds) {{
             const seen = new Set();
             const queue = [...seeds];
             const hits = [];"
    );
    let report = support::with_fixture(
        "api",
        |builder| builder.extension(core_probe::init()),
        move |runtime| {
            runtime.run_main_code("main", source + SEAL_WALK)?;
            support::eval_json(runtime, "globalThis.report")
        },
    )
    .unwrap();
    assert_eq!(report["hits"], json!([]), "{report}");
    assert!(report["visited"].as_u64().unwrap() > 2000, "{report}");
}

/// The rest of `walk`: every own property, getter result and prototype, breadth first.
const SEAL_WALK: &str = "
             while (queue.length > 0) {
               const [object, path] = queue.shift();
               if (object === null || (typeof object !== 'object' && typeof object !== 'function') || seen.has(object)) continue;
               seen.add(object);
               if (isCore(object)) hits.push(path);
               let keys = [];
               try { keys = Reflect.ownKeys(object); } catch { continue; }
               for (const key of keys) {
                 let descriptor;
                 try { descriptor = Object.getOwnPropertyDescriptor(object, key); } catch { continue; }
                 if (descriptor === undefined) continue;
                 const name = `${path}.${String(key)}`;
                 if (typeof key === 'string' && key.startsWith('op_')) hits.push(name);
                 for (const next of [descriptor.value, descriptor.get, descriptor.set]) {
                   if (next !== undefined) queue.push([next, name]);
                 }
                 if (descriptor.get !== undefined) {
                   try { queue.push([descriptor.get.call(object), `${name}()`]); } catch {}
                 }
               }
               try { queue.push([Object.getPrototypeOf(object), `${path}.__proto__`]); } catch {}
             }
             return { visited: seen.size, hits };
         }";

// Records what reaches deno_core's two consumer error callbacks, as a test runner would.
extension!(
    error_callbacks,
    js = ["ext:error_callbacks/callbacks.js" = {
        source = "((core) => {
  const seen = [];
  globalThis[Symbol.for('test.uncaught')] = seen;
  core.setReportExceptionCallback((error) => { seen.push(`exception: ${error.message}`); });
  core.setUnhandledPromiseRejectionHandler((_promise, reason) => {
    seen.push(`rejection: ${reason.message}`);
    return true;
  });
})(Deno.core);"
    }]
);

const CALLBACKS_MAIN: &str = "
    const seen = globalThis[Symbol.for('test.uncaught')];
    export async function fire() {
      setTimeout(() => { throw new Error('timer'); }, 0);
      Promise.reject(new Error('rejection'));
      queueMicrotask(() => { throw new Error('microtask'); });
      setImmediate(() => { throw new Error('immediate'); });
      await new Promise((resolve) => setTimeout(resolve, 0));
      await new Promise((resolve) => setImmediate(resolve));
      return [...seen].sort();
    }
    export async function load(url) {
      try {
        await import(url);
        return 'loaded';
      } catch (error) {
        return `${error.name}: ${error.message}`;
      }
    }
    export const seenSoFar = () => [...seen];
    export const add = (a, b) => a + b;
    export const spin = () => { for (;;) {} };
    export const never = () => new Promise(() => {});
";

/// Runs `f` on a runtime rooted at `fixtures/api`, with the error callbacks set and
/// `CALLBACKS_MAIN` as the main module.
fn with_callbacks<T: Send + 'static>(
    f: impl FnOnce(
        &mut compact_engine::Runtime,
        &compact_engine::ModuleHandle,
    ) -> Result<T, EngineError>
    + Send
    + 'static,
) -> Result<T, EngineError> {
    support::with_fixture(
        "api",
        |builder| builder.extension(error_callbacks::init()),
        |runtime| {
            let main = runtime.run_main_code("main", CALLBACKS_MAIN)?;
            f(runtime, &main)
        },
    )
}

/// The `file:` URL of a module in `fixtures/api`, as a call argument.
fn fixture_url(name: &str) -> Arg {
    let url = compact_engine::Url::from_file_path(support::fixture("api").join(name)).unwrap();
    Arg::Json(url.as_str().into())
}

#[test]
fn a_consumer_extension_receives_uncaught_errors_through_core_callbacks() {
    let (seen, loaded, sum) = with_callbacks(|runtime, main| {
        let seen = runtime.call(main, "fire", &[])?;
        let seen = runtime.value_json(&seen)?;
        let loaded = runtime.call(main, "load", &[fixture_url("throws-at-top-level.mjs")])?;
        let loaded = runtime.value_json(&loaded)?;
        let sum = runtime.call(main, "add", &[Arg::Json(2.into()), Arg::Json(3.into())])?;
        Ok((seen, loaded, runtime.deserialize::<i64>(&sum)?))
    })
    .unwrap();
    assert_eq!(
        seen,
        json!([
            "exception: immediate",
            "exception: microtask",
            "exception: timer",
            "rejection: rejection"
        ])
    );
    assert_eq!(loaded, json!("TypeError: top level"));
    assert_eq!(sum, 5);
}

#[test]
fn terminate_and_unsettled_still_end_a_call_with_the_core_callbacks_set() {
    let (spun, after) = with_callbacks(|runtime, main| {
        terminate_after(runtime, Duration::from_millis(200));
        let spun = runtime.call(main, "spin", &[]).map(drop).unwrap_err();
        let after = runtime.call(main, "add", &[]).map(drop).unwrap_err();
        Ok((spun, after))
    })
    .unwrap();
    assert!(matches!(spun, EngineError::Terminated), "{spun:?}");
    assert!(matches!(after, EngineError::Terminated), "{after:?}");

    let never =
        with_callbacks(|runtime, main| Ok(runtime.call(main, "never", &[]).map(drop).unwrap_err()))
            .unwrap();
    assert!(matches!(never, EngineError::Unsettled), "{never:?}");
}

#[test]
fn a_microtask_throw_during_module_evaluation_is_pinned() {
    // With the callbacks set the module finishes loading and the callback takes the error,
    // where without them the runtime fails.
    let (loaded, seen) = with_callbacks(|runtime, main| {
        let loaded = runtime.call(
            main,
            "load",
            &[fixture_url("microtask-throw-during-load.mjs")],
        )?;
        let loaded = runtime.value_json(&loaded)?;
        let seen = runtime.call(main, "seenSoFar", &[])?;
        Ok((loaded, runtime.value_json(&seen)?))
    })
    .unwrap();
    assert_eq!(loaded, json!("loaded"));
    assert_eq!(seen, json!(["exception: micro"]));
}
