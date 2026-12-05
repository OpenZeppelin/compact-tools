//! Globals and builtins against Node: each fixture prints one line per behaviour, and the
//! engine's transcript must equal Node's byte for byte. Rows where the engine differs from
//! Node on purpose are Rust tests here.

mod support;

use std::path::Path;
use std::time::{Duration, Instant};

use compact_engine::{
    Console, EngineError, Output, Runtime, RuntimeBuilder, TraceEntry, TraceKind,
};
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
fn builtins_match_node() {
    let output = transcript("builtins.mjs");
    assert_eq!(output.stderr, "");
    assert_eq!(output.stdout, expected("builtins.out"));
}

/// Runs `source` as the main module with `configure`, then returns `globalThis.out`.
fn main_out(
    configure: impl FnOnce(RuntimeBuilder) -> RuntimeBuilder + Send + 'static,
    source: &'static str,
) -> Value {
    support::with_fixture("node-host", configure, move |runtime| {
        runtime.run_main_code("main", source)?;
        support::eval_json(runtime, "globalThis.out")
    })
    .unwrap()
}

#[test]
fn an_inert_builtin_throws_on_call_and_is_traced() {
    let (out, trace) = support::with_fixture(
        "node-host",
        |builder| builder.trace(true),
        |runtime| {
            runtime.run_main_code(
                "main",
                "import net, { connect } from 'node:net';
                 let error;
                 try { connect(); } catch (e) { error = [e.code, e.message]; }
                 let constructed;
                 try { new net.Socket(); } catch (e) { constructed = e.code; }
                 globalThis.out = [typeof net, typeof connect, typeof net.Socket, error, constructed];",
            )?;
            let out = support::eval_json(runtime, "globalThis.out")?;
            Ok((out, runtime.trace()))
        },
    )
    .unwrap();
    assert_eq!(
        out,
        json!([
            "object",
            "function",
            "function",
            [
                "ERR_ENGINE_UNAVAILABLE",
                "compact-engine: node:net.connect is not available"
            ],
            "ERR_ENGINE_UNAVAILABLE"
        ])
    );
    let entry = |capability: &str, kind| {
        trace
            .iter()
            .find(|entry| entry.capability == capability && entry.kind == kind)
            .map(|entry| entry.count)
    };
    assert_eq!(entry("node:net", TraceKind::Inert), Some(1));
    assert!(
        entry("node:net.connect", TraceKind::Inert).is_some(),
        "{trace:?}"
    );
    assert!(
        entry("node:net.Socket", TraceKind::Inert).is_some(),
        "{trace:?}"
    );
}

#[test]
fn shims_and_absent_globals_are_traced() {
    let trace = support::with_fixture(
        "node-host",
        |builder| builder.trace(true),
        |runtime| {
            runtime.run_main_code(
                "main",
                "import 'node:path'; import fs from 'node:fs'; fs.existsSync('x');
                 globalThis.out = [typeof fetch, typeof fetch, 'fetch' in globalThis];",
            )?;
            Ok(runtime.trace())
        },
    )
    .unwrap();
    assert_eq!(
        trace,
        [
            TraceEntry {
                capability: "fetch".to_owned(),
                kind: TraceKind::AbsentGlobal,
                count: 2
            },
            TraceEntry {
                capability: "node:fs".to_owned(),
                kind: TraceKind::Shim,
                count: 1
            },
            TraceEntry {
                capability: "node:path".to_owned(),
                kind: TraceKind::Shim,
                count: 1
            },
        ]
    );
}

#[test]
fn the_trace_is_advisory_a_script_can_forge_and_skip_entries() {
    let trace = support::with_fixture(
        "node-host",
        |builder| builder.trace(true),
        |runtime| {
            runtime.run_main_code(
                "main",
                "const internal = globalThis[Symbol.for('compact-engine.internal')];
                 internal.record('inert', 'node:child_process.spawn');
                 internal.builtinExport('fs', 'existsSync')('x');",
            )?;
            Ok(runtime.trace())
        },
    )
    .unwrap();
    assert_eq!(
        trace,
        [TraceEntry {
            capability: "node:child_process.spawn".to_owned(),
            kind: TraceKind::Inert,
            count: 1
        }]
    );
}

#[test]
fn the_trace_is_empty_when_tracing_is_off() {
    let trace = node_host(|runtime| {
        runtime.run_main_code("main", "import 'node:net'; typeof fetch;")?;
        Ok(runtime.trace())
    })
    .unwrap();
    assert_eq!(trace, []);
}

compact_engine::deno_core::extension!(
    trace_recorder,
    js = ["ext:trace_recorder/record.js" = {
        source = "((ops) => {
  globalThis.recordTrace = (kind) => ops.op_engine_trace(kind, 'recorded');
})(Deno.core.ops);"
    }]
);

#[test]
fn an_unknown_trace_kind_throws_instead_of_vanishing() {
    let (thrown, trace) = support::with_fixture(
        "node-host",
        |builder| builder.trace(true).extension(trace_recorder::init()),
        |runtime| {
            let thrown = support::eval_json(
                runtime,
                "recordTrace('shim');
                 try { recordTrace('shims'); 'recorded'; } catch (error) { error.name; }",
            )?;
            Ok((thrown, runtime.trace()))
        },
    )
    .unwrap();
    assert_eq!(thrown, json!("TypeError"));
    assert_eq!(
        trace,
        [TraceEntry {
            capability: "recorded".to_owned(),
            kind: TraceKind::Shim,
            count: 1,
        }]
    );
}

#[test]
fn an_unshimmed_builtin_like_stream_is_inert() {
    let out = main_out(
        |builder| builder,
        "import { Duplex } from 'node:stream';
         try { new Duplex(); globalThis.out = 'constructed'; }
         catch (e) { globalThis.out = e.code; }",
    );
    assert_eq!(out, json!("ERR_ENGINE_UNAVAILABLE"));
}

/// Node 24.15.0 gives `[true, "function", "function", "no error", "function", "function",
/// "no error", "undefined"]`: its `process` and `console` carry every member.
#[test]
fn a_global_backed_builtin_is_the_global_and_lacks_what_the_global_lacks() {
    let (out, trace) = support::with_fixture(
        "node-host",
        |builder| builder.trace(true),
        |runtime| {
            runtime.run_main_code(
                "main",
                "import nodeProcess, { exitCode, umask } from 'node:process';
                 import { table } from 'node:console';
                 const code = (run) => { try { run(); return 'no error'; } catch (e) { return e.code; } };
                 const promises = await import('node:timers/promises');
                 globalThis.out = [
                   nodeProcess === process, typeof process.umask, typeof umask, code(umask),
                   typeof console.table, typeof table, code(() => promises.setTimeout(1)),
                   typeof exitCode,
                 ];",
            )?;
            let out = support::eval_json(runtime, "globalThis.out")?;
            Ok((out, runtime.trace()))
        },
    )
    .unwrap();
    assert_eq!(
        out,
        json!([
            true,
            "undefined",
            "function",
            "ERR_ENGINE_UNAVAILABLE",
            "undefined",
            "function",
            "ERR_ENGINE_UNAVAILABLE",
            "undefined"
        ])
    );
    let shims: Vec<_> = trace
        .iter()
        .filter(|entry| entry.kind == TraceKind::Shim)
        .map(|entry| entry.capability.as_str())
        .collect();
    assert_eq!(shims, ["node:console", "node:process"]);
    assert!(
        !trace
            .iter()
            .any(|entry| entry.capability == "process.exitCode"),
        "importing node:process read process.exitCode: {trace:?}"
    );
}

/// Node 24.15.0 exits at once on the same script and runs neither callback.
#[test]
fn unrefed_timers_and_immediates_do_not_keep_the_event_loop_running() {
    let started = Instant::now();
    let stdout = node_host(|runtime| {
        runtime.run_main_code(
            "main",
            "setTimeout(() => console.log('timer'), 60_000).unref();
             setImmediate(() => console.log('immediate')).unref();",
        )?;
        runtime.run_event_loop()?;
        Ok(runtime.take_output().stdout)
    })
    .unwrap();
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(stdout, "");
}

#[test]
fn a_tampered_immediate_handle_does_not_keep_the_event_loop_running() {
    const TAMPER: [&str; 3] = [
        "imm[refed] = false;",
        "imm[refed] = false; imm.ref();",
        "imm._destroyed = true;",
    ];
    for tamper in TAMPER {
        let stdout = node_host(move |runtime| {
            let handle = runtime.interrupt_handle();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(10));
                handle.terminate();
            });
            runtime.run_main_code(
                "main",
                format!(
                    "const imm = setImmediate(() => console.log('ran'));
                     const refed = Object.getOwnPropertySymbols(imm)
                       .find((symbol) => symbol.description === 'refed');
                     {tamper}"
                ),
            )?;
            Ok(runtime.take_output().stdout)
        });
        assert_eq!(stdout.unwrap(), "ran\n", "{tamper}");
    }
}

/// Node 24.15.0 prints `unref fired` and `ref fired`: a ref'd timer keeps the loop up.
#[test]
fn an_unrefed_timer_fires_while_another_timer_keeps_the_loop_running() {
    let stdout = node_host(|runtime| {
        runtime.run_main_code(
            "main",
            "setTimeout(() => console.log('unref fired'), 1).unref();
             setTimeout(() => console.log('ref fired'), 50);",
        )?;
        runtime.run_event_loop()?;
        Ok(runtime.take_output().stdout)
    })
    .unwrap();
    assert_eq!(stdout, "unref fired\nref fired\n");
}

/// Node 24.15.0 runs the callback a second time.
#[test]
fn refreshing_a_timer_that_already_fired_throws_unavailable() {
    let out = main_out(
        |builder| builder,
        "const fired = setTimeout(() => {}, 1);
         await new Promise((resolve) => setTimeout(resolve, 10));
         try { fired.refresh(); globalThis.out = 'refreshed'; }
         catch (e) { globalThis.out = e.code; }",
    );
    assert_eq!(out, json!("ERR_ENGINE_UNAVAILABLE"));
}

/// Node 24.15.0 returns a `BigInt` size and `Buffer` names.
#[test]
fn fs_options_the_shim_lacks_throw_unavailable() {
    let out = main_out(
        |builder| builder,
        "import fs from 'node:fs';
         const code = (run) => { try { run(); return 'no error'; } catch (e) { return e.code; } };
         globalThis.out = [
           code(() => fs.statSync('files', { bigint: true })),
           code(() => fs.lstatSync('files', { bigint: true })),
           code(() => fs.readdirSync('files', { encoding: 'buffer' })),
         ];",
    );
    assert_eq!(out, json!(["ERR_ENGINE_UNAVAILABLE"; 3].to_vec()));
}

#[test]
fn events_is_a_shim_and_its_unlisted_exports_are_inert() {
    let (out, trace) = support::with_fixture(
        "node-host",
        |builder| builder.trace(true),
        |runtime| {
            runtime.run_main_code(
                "main",
                "import EventEmitter, { once } from 'node:events';
                 const code = (run) => { try { run(); return 'no error'; } catch (e) { return e.code; } };
                 globalThis.out = [
                   code(() => once(new EventEmitter(), 'x')),
                   code(() => new EventEmitter({ captureRejections: true })),
                   code(() => { EventEmitter.captureRejections = true; }),
                   code(() => { EventEmitter.captureRejections = false; }),
                 ];",
            )?;
            let out = support::eval_json(runtime, "globalThis.out")?;
            Ok((out, runtime.trace()))
        },
    )
    .unwrap();
    assert_eq!(
        out,
        json!([
            "ERR_ENGINE_UNAVAILABLE",
            "ERR_ENGINE_UNAVAILABLE",
            "ERR_ENGINE_UNAVAILABLE",
            "no error"
        ])
    );
    let kinds = |capability: &str| -> Vec<TraceKind> {
        trace
            .iter()
            .filter(|entry| entry.capability == capability)
            .map(|entry| entry.kind)
            .collect()
    };
    assert_eq!(kinds("node:events"), [TraceKind::Shim]);
    assert_eq!(kinds("node:events.once"), [TraceKind::Inert]);
}

#[test]
fn an_emitter_over_its_listener_limit_warns_once_on_stderr() {
    let output = node_host(|runtime| {
        runtime.run_main_code(
            "main",
            "import { EventEmitter } from 'node:events';
             class Socket extends EventEmitter {}
             const socket = new Socket();
             for (let index = 0; index < 12; index += 1) socket.on('data', () => {});",
        )?;
        Ok(runtime.take_output())
    })
    .unwrap();
    assert_eq!(
        output.stderr,
        "MaxListenersExceededWarning: Possible EventEmitter memory leak detected. 11 data \
         listeners added to [Socket]. MaxListeners is 10. Use emitter.setMaxListeners() to \
         increase limit\n"
    );
}

#[test]
fn fs_write_functions_throw_and_write_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("written");
    let target_text = target.to_string_lossy().into_owned();
    let out = main_out(
        move |builder| builder.env([("TARGET", target_text)]),
        "import fs from 'node:fs';
         const target = process.env.TARGET;
         const writes = [
           () => fs.writeFileSync(target, 'x'),
           () => fs.appendFileSync(target, 'x'),
           () => fs.mkdirSync(target),
           () => fs.rmSync(target),
           () => fs.copyFileSync('/dev/null', target),
           () => fs.symlinkSync('/dev/null', target),
         ];
         globalThis.out = [
           writes.map((write) => { try { write(); return 'wrote'; } catch (e) { return e.code; } }),
           fs.existsSync(target),
         ];",
    );
    assert_eq!(
        out,
        json!([
            [
                "ERR_ENGINE_UNAVAILABLE",
                "ERR_ENGINE_UNAVAILABLE",
                "ERR_ENGINE_UNAVAILABLE",
                "ERR_ENGINE_UNAVAILABLE",
                "ERR_ENGINE_UNAVAILABLE",
                "ERR_ENGINE_UNAVAILABLE"
            ],
            false
        ])
    );
    assert!(!target.exists());
}

#[test]
fn every_fs_function_but_the_six_reads_throws_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("written");
    let target_text = target.to_string_lossy().into_owned();
    let out = main_out(
        move |builder| builder.env([("TARGET", target_text)]),
        "import fs from 'node:fs';
         const reads = ['readFileSync', 'existsSync', 'readdirSync', 'statSync', 'lstatSync', 'realpathSync'];
         const target = process.env.TARGET;
         const outcome = (run) => { try { run(); return 'no error'; } catch (e) { return e.code; } };
         const calls = Object.keys(fs)
           .filter((key) => !reads.includes(key) && typeof fs[key] === 'function')
           .map((key) => [key, outcome(() => fs[key](target, target, () => {}))]);
         for (const key of ['writeFile', 'appendFile', 'mkdir', 'rm', 'copyFile', 'open']) {
           calls.push([`promises.${key}`, outcome(() => fs.promises[key](target, target))]);
         }
         globalThis.out = [
           calls.length,
           calls.filter(([, code]) => code !== 'ERR_ENGINE_UNAVAILABLE'),
           fs.readdirSync(target.slice(0, target.lastIndexOf('/'))),
         ];",
    );
    assert!(out[0].as_u64().unwrap() > 80, "{out}");
    assert_eq!(out[1], json!([]), "{out}");
    assert_eq!(out[2], json!([]), "{out}");
    assert!(!target.exists());
}

#[test]
fn each_fs_op_refuses_a_relative_path_the_shim_let_through() {
    // A patched `startsWith` makes the shim pass `Cargo.toml` on as is; this test's host
    // cwd is the crate directory, where that file exists.
    let out = main_out(
        |builder| builder,
        "import fs from 'node:fs';
         const original = String.prototype.startsWith;
         const attempt = (run) => {
           String.prototype.startsWith = () => true;
           try { return run(); } catch (error) { return error.code; }
           finally { String.prototype.startsWith = original; }
         };
         globalThis.out = [
           attempt(() => fs.readFileSync('Cargo.toml').length),
           attempt(() => fs.readFileSync('Cargo.toml', 'utf8').length),
           attempt(() => fs.readdirSync('src').length),
           attempt(() => fs.statSync('Cargo.toml').size),
           attempt(() => fs.lstatSync('Cargo.toml').size),
           attempt(() => fs.realpathSync('Cargo.toml')),
           attempt(() => fs.existsSync('Cargo.toml')),
         ];",
    );
    let refused = json!("ERR_INVALID_ARG_VALUE");
    assert_eq!(
        out,
        json!([refused, refused, refused, refused, refused, refused, false])
    );
}

#[test]
fn reading_a_file_that_is_not_a_regular_file_is_refused() {
    let out = main_out(
        |builder| builder,
        "import fs from 'node:fs';
         const attempt = (run) => { try { return run(); } catch (error) { return error.code; } };
         globalThis.out = [
           attempt(() => fs.readFileSync('/dev/null').length),
           attempt(() => fs.readFileSync('/dev/null', 'utf8')),
           attempt(() => fs.readFileSync('/dev/null', 'latin1')),
           fs.statSync('/dev/null').isFile(),
         ];",
    );
    assert_eq!(out, json!(["EINVAL", "EINVAL", "EINVAL", false]));
}

#[test]
fn a_module_or_commonjs_source_that_is_not_a_regular_file_is_refused() {
    let (main, cjs) = node_host(|runtime| {
        let main = runtime.run_main_module(Path::new("/dev/null")).unwrap_err();
        let cjs = support::eval_json(
            runtime,
            "try {
               globalThis[Symbol.for('compact-engine.internal')]
                 .loadCjs('/dev/null', 'file:///dev/null');
               'loaded';
             } catch (error) { error.message; }",
        )?;
        Ok((main, cjs))
    })
    .unwrap();
    let EngineError::Script(main) = main else {
        panic!("{main:?}");
    };
    assert_eq!(main.code.as_deref(), Some("ERR_MODULE_NOT_FOUND"));
    assert!(
        main.message.ends_with("not a regular file"),
        "{}",
        main.message
    );
    assert!(
        cjs.as_str()
            .is_some_and(|text| text.ends_with("not a regular file")),
        "{cjs}"
    );
}

#[test]
fn fs_relative_paths_resolve_from_the_configured_cwd() {
    let cwd = std::fs::canonicalize(support::fixture("node-host/files")).unwrap();
    let cwd_text = cwd.to_string_lossy().into_owned();
    let out = main_out(
        move |builder| builder.cwd(cwd_text),
        "import fs from 'node:fs';
         import path from 'node:path';
         globalThis.out = [
           fs.readFileSync('text.txt', 'utf8'),
           fs.existsSync('./text.txt'),
           fs.readdirSync('nested'),
           fs.statSync('nested').isDirectory(),
           path.basename(fs.realpathSync('link.txt')),
           path.resolve('x') === path.join(process.cwd(), 'x'),
         ];",
    );
    assert_eq!(
        out,
        json!(["hello fs\n", true, ["data.json"], true, "text.txt", true])
    );
}

#[test]
fn os_tmpdir_and_homedir_come_from_the_builder_env() {
    let defaults = main_out(
        |builder| builder,
        "import os from 'node:os'; globalThis.out = [os.tmpdir(), os.homedir()];",
    );
    assert_eq!(defaults, json!(["/tmp", ""]));
    let configured = main_out(
        |builder| builder.env([("TMPDIR", "/scratch/"), ("HOME", "/home/someone")]),
        "import os from 'node:os'; globalThis.out = [os.tmpdir(), os.homedir()];",
    );
    assert_eq!(configured, json!(["/scratch", "/home/someone"]));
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
fn process_platform_and_arch_are_node_names_for_the_build_target() {
    let platform = if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "windows") {
        "win32"
    } else {
        std::env::consts::OS
    };
    let arch = if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        std::env::consts::ARCH
    };
    assert_eq!(
        eval("[process.platform, process.arch]"),
        json!([platform, arch])
    );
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
    let value = main_out(
        |builder| builder,
        "import fs from 'node:fs';
         globalThis.out = [() => fs.readFileSync(123), () => new URL(5),
           () => crypto.getRandomValues(new Float64Array(1)),
           () => new TextDecoder().decode('x'), () => Buffer.from({})]
           .map((run) => { try { run(); return 'no error'; } catch (e) { return e.name; } });",
    );
    assert_eq!(
        value,
        json!([
            "TypeError",
            "TypeError",
            "TypeMismatchError",
            "TypeError",
            "TypeError"
        ])
    );
}
