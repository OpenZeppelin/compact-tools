# compact-engine

An embedded V8 that runs JavaScript and TypeScript with no Node process. It loads the
compiler's emitted `contract/index.js`, the project's installed
`@midnight-ntwrk/compact-runtime` and its wasm, and a project's own modules. Not
published: the Rust tools built on it ship as binaries.

It is a library and nothing more:

- No spec runner: no `describe`, `it` or `expect`. That is [`compact-test`](../compact-test).
- No simulator. That is [`compact-sim`](../compact-sim).
- No CLI.
- Not a sandbox: JS reads any file the process can read, and consumer ops run with the
  embedder's rights.

An unmodified compiled contract, its runtime and the runtime's wasm print the same bytes
as Node 24.15.0 for each pinned runtime:

| Compiler | `@midnight-ntwrk/compact-runtime` | Result |
|---|---|---|
| 0.36.0 | 0.21.0 | identical to Node |
| 0.34.0 | 0.19.0 | identical to Node |
| 0.31.0 | 0.16.0 | identical to Node |
| 0.36.0 | 0.16.0 | Node's version-mismatch error |

Planned users: [`compact-test`](../compact-test), [`compact-sim`](../compact-sim),
[`compact-profile`](../compact-profile), [`compact-deploy`](../compact-deploy).

## Example

The same code is the crate-level doc test.

```rust
use std::sync::mpsc;

use compact_engine::{Arg, Console, EngineError, ScriptErrorKind};

fn main() -> Result<(), EngineError> {
    let (send_handle, handle) = mpsc::channel();
    // The closure runs on a new JS thread and gets that thread's only builder.
    let thread = compact_engine::spawn("example", move |builder| {
        let mut runtime = builder
            .project_root(env!("CARGO_MANIFEST_DIR"))
            .console(Console::Capture)
            .build()?;
        let module = runtime.run_main_code(
            "main",
            "console.log('loaded');
             export const add = (a, b) => a + b;
             export const fail = () => { throw new TypeError('bad input'); };
             export const spin = () => { for (;;) {} };",
        )?;
        assert_eq!(runtime.take_output().stdout, "loaded\n");

        let sum = runtime.call(&module, "add", &[Arg::Json(2.into()), Arg::Json(3.into())])?;
        assert_eq!(runtime.deserialize::<i64>(&sum)?, 5);

        let Err(EngineError::Script(error)) = runtime.call(&module, "fail", &[]) else {
            panic!("fail did not throw");
        };
        assert_eq!(error.kind, ScriptErrorKind::Uncaught);
        assert_eq!(error.headline(), "TypeError: bad input");

        // Another thread terminates the spin, whichever of the two starts first.
        send_handle.send(runtime.interrupt_handle()).unwrap();
        let stopped = runtime.call(&module, "spin", &[]);
        assert!(matches!(stopped, Err(EngineError::Terminated)));
        Ok(())
    })?;
    handle.recv().unwrap().terminate();
    thread.join()?
}
```

## API by task

| Task | API |
|---|---|
| Start a JS thread | `spawn(name, f)` returns a `JsThread<T>`; `run(f)` spawns and joins |
| Build the runtime | `f` receives a `RuntimeBuilder`; set it up, then `build()` |
| Run the main module | `run_main_module(path)`, or `run_main_code(specifier, source)` for source text |
| Load another module | `import(specifier)`, resolved from the project root |
| Call an export | `call(&module, export, &[Arg])`: `Arg::Json`, `Arg::Bytes` or `Arg::Value` |
| Run a classic script | `execute_script(name, source)` returns its completion value |
| Run pending timers | `run_event_loop()` |
| Read a value back | `value_json`, `value_string`, `value_bytes`, `deserialize::<T>` |
| Read console output | `Console::Capture`, then `take_output()` |
| Stop a runaway script | `interrupt_handle()` on the JS thread, `terminate()` from any thread |
| See what JS touched | `RuntimeBuilder::trace(true)`, then `trace()` |
| Handle an error | match `EngineError`; `Script(ScriptError)` carries `kind`, `name`, `message`, `code`, `stack`, `frames`, `cause` |

`ScriptError.kind` is `Load` when resolving, reading, transforming, parsing, linking or
compiling a module failed, and `Uncaught` for anything JS threw or rejected after that.
`code` holds an engine or resolver code such as `ERR_MODULE_NOT_FOUND`; a `code` that
user code assigned is not carried. An `AggregateError` keeps only its outer error.

Builder settings:

| Setting | Default | Rule |
|---|---|---|
| `project_root` | none: `build` fails | Absolute directory. Relative main paths and bare imports from built-in modules resolve from it |
| `cwd` | the project root | Absolute. `process.cwd()` and the base of relative `node:fs` paths |
| `env` | empty | The whole of `process.env`; the host environment is never read |
| `argv` | empty | `process.argv` is `node`, the main module, then these |
| `conditions` | none | Added to Node's `node`, `import` or `require`, `module-sync` and `default` |
| `console` | `Console::Inherit` | `Inherit`, `Capture` or `Custom(Box<dyn ConsoleSink>)` |
| `builtin_module` | none | See [extension points](#extension-points) |
| `module_hook` | none | See [extension points](#extension-points) |
| `extension` | none | See [extension points](#extension-points) |
| `external_source_maps` | off | See [source maps](#source-maps) |
| `trace` | off | Counts each builtin, inert and absent-global use |

## Extension points

| Point | What it does | Rules |
|---|---|---|
| `builtin_module(specifier, source)` | Serves an ES module for imports of exactly `specifier`, at `engine:<specifier>` | Fixed at `build`. Its bare imports resolve from the project root; a relative import from it fails |
| `module_hook(impl ModuleHook)` | Sees every import, dynamic import and `require` after Node resolution, and may substitute a built-in module or a URL | Runs once per request; its result is not resolved or hooked again. Not called for the main module or `import`. A panic in it fails that import with a JS error, code `ERR_ENGINE_CALLBACK_PANIC` (`ERR_MODULE_NOT_FOUND` for a dynamic import) |
| `extension(Extension)` | Adds a `deno_core` extension and its ops | See below |
| `Console::Custom(Box<dyn ConsoleSink>)` | Receives each console write with its stream | Runs on the JS thread and may borrow `op_state()`. A panic in it becomes a JS error with code `ERR_ENGINE_CALLBACK_PANIC` |
| `op_state()` | Per-runtime state ops read | Put consumer state in after `build`. Hold no borrow across another engine call |

Extensions and ops:

- Define ops with `#[op2]` and `extension!`. Both expand to `::deno_core` paths, so the
  consumer crate depends on `deno_core = "=0.413.0"` itself, the version this crate
  re-exports as `compact_engine::deno_core`.
- JS reaches an op only through the extension's own `js` files. They run before the
  engine's bootstrap: `Deno.core.ops` is there, `Buffer`, `process` and the timers are
  not. Put what JS needs on a global, keyed by a `Symbol.for` name.
- An op that panics aborts the process.
- An op that blocks on the thread's tokio runtime (`Handle::block_on`) aborts the process
  when it runs inside `run_main_*`, `import`, `call` or `run_event_loop`. Write async
  ops.
- Never create a `JsRuntime` or set V8 flags in a consumer crate. The root `clippy.toml`
  bans both; a crate with its own `clippy.toml` must copy those lines.

## Threads

- One process-wide thread, `compact-engine-v8`, initialises V8 and spawns every JS
  thread, so every isolate descends from it, `cargo test` threads included.
- Each JS thread gets exactly one `RuntimeBuilder`, and `build` consumes it: a thread
  holds at most one runtime.
- `Runtime`, `RuntimeBuilder`, `JsValue` and `ModuleHandle` are not `Send`. A value or
  module handle cannot reach another runtime.
- `InterruptHandle` is `Send` and `Clone`: it is the one way to act on a runtime from
  another thread.
- A `JsValue` dropped after its runtime is harmless.
- A panic in the `spawn` closure reaches `JsThread::join` as `EngineError::Panicked`;
  the next `spawn` works.
- JS threads have a 64 MiB stack: swc's recursion needs it.
- Each runtime has its own resolver, `package.json` cache, conditions and host state.
- Inside an op, never wait on another JS thread's result.

## Modules

Resolution follows Node:

- Bare specifiers walk `node_modules` up from the importing file, scoped packages
  included. From a built-in module the walk starts at the project root.
- `exports` and `imports` with conditions (first matching key in file order), arrays and
  `*` patterns. Targets that leave their package fail with `ERR_INVALID_PACKAGE_TARGET`
  or `ERR_INVALID_MODULE_SPECIFIER`.
- Without `exports`: `main`, then `index`, with Node's extension probes.
- `#` imports through the nearest `package.json`.
- Every resolved file is canonicalised: a symlinked package is one module instance. A
  symlink loop is `ERR_MODULE_NOT_FOUND`. An unparsable `package.json` is
  `ERR_INVALID_PACKAGE_CONFIG`.
- A relative ESM specifier names an exact file. The one fallback: `x.js` loads `x.ts`
  when `x.js` does not exist (`.mjs` to `.mts`), for relative, absolute and `#` targets.
- `file:`, `node:`, `engine:` (built-in modules) and `engine-main:` (main code) are the
  only schemes, also for a URL a hook returns.
- Invalid UTF-8 decodes to U+FFFD and a leading BOM is skipped, as in Node.

Formats:

| File | Loads as |
|---|---|
| `.mjs`, `.js` under `"type": "module"` | ES module |
| `.cjs`, `.js` otherwise, extensionless outside a module scope | CommonJS |
| `.json` | JSON; an ES import needs `with { type: 'json' }` |
| `.wasm` | WebAssembly ES module |
| `.ts`, `.mts` | TypeScript, as an ES module |
| `.cts`, `.tsx`, `.d.ts`, `.node`, anything else | load error `ERR_UNKNOWN_FILE_EXTENSION` naming the file |

TypeScript:

- First pass: strip-only. Types become whitespace, so every line and column is the `.ts`
  position and no source map is needed.
- Fallback for enums, runtime namespaces and parameter properties: swc's transform. Its
  source map is kept, and frames in that file map back to the `.ts` file.
- Class fields keep define semantics in both passes (`x!: T` is an own property), as
  under vitest.
- No import elision: a type imported without `type` fails at link with V8's error.
- Decorators, and any other syntax swc cannot parse, are a load error with code
  `ERR_INVALID_TYPESCRIPT_SYNTAX` and the `file:line:col` of each diagnostic.
- `require` of a `.ts` file throws `ERR_REQUIRE_ESM`.

CommonJS:

- `require` with Node's wrapper parameters, cache and `require` conditions; a cycle sees
  the partial `module.exports`.
- `import` of a CommonJS file gives `module.exports` as the default and as
  `"module.exports"`, plus the named exports a static analysis finds, re-exports
  followed. `import` and `require` share one `module.exports`.
- `require` of JSON parses once; `require` of an ES module throws `ERR_REQUIRE_ESM`; a
  `.node` addon is a load error.
- No `require.resolve` or `require.cache`; `node:module` is inert, so no `createRequire`.

WebAssembly: through `fs.readFileSync` plus `new WebAssembly.Module`, or imported as an
ES module. The runtime's Node entry uses the first.

### Source maps

- Off by default, as in Node without `--enable-source-maps`.
- `external_source_maps(true)` applies the map file an ES module names in its
  `sourceMappingURL` comment, such as the compiler's `index.js.map`. Contract frames then
  point at the `.compact` source.
- Never for a module under `node_modules`, and never when a source the map names is
  missing.
- Exception: a map inlined as a `data:` URL is applied by `deno_core` whatever the
  setting, under `node_modules` too.

## Host surface

Globals:

| Global | State | Members |
|---|---|---|
| ECMAScript built-ins, `WebAssembly`, `queueMicrotask` | V8 | `Temporal` is removed |
| `structuredClone` | real | |
| `console` | subset | `log`, `info`, `debug` to stdout; `warn`, `error`, `trace` to stderr |
| `process` | subset | `env`, `argv`, `platform`, `arch`, `version` (`v24.15.0`), `versions.node`, `release.name`, `cwd()`, `nextTick`, `hrtime`, `hrtime.bigint`, `memoryUsage` (zeros), `emitWarning`, `stdout.write`, `stderr.write` (`isTTY` false). `on`, `once`, `off` accept listeners that never run; `emit` returns false. `exit`, `abort`, `kill`, `chdir` inert; `exitCode` reads `undefined`, a write throws |
| `Buffer` | subset | `from`, `alloc`, `allocUnsafe`, `concat`, `isBuffer`, `byteLength`, `compare`; `toString`, `equals`, `compare`, `copy`, `slice`, `write`, `fill`, `toJSON`, unsigned 8, 16, 32 and 64-bit reads and writes. Encodings `utf8`, `hex`, `base64`, `base64url`, `latin1`/`binary`, `ascii` |
| `TextEncoder`, `TextDecoder` | subset | UTF-8 only; `fatal` and `ignoreBOM` |
| `atob`, `btoa`, `DOMException` | real | |
| `URL` | subset | constructor, `canParse`, read-only `href`, `protocol`, `username`, `password`, `host`, `hostname`, `port`, `pathname`, `search`, `hash`, `origin`, `toString`, `toJSON`. No setters, no `searchParams` |
| `crypto` | subset | `getRandomValues` (65,536 bytes at most), `randomUUID`. No `subtle` |
| `setTimeout`, `setInterval`, `setImmediate`, their `clear*` | subset | Handles have no `ref`, `unref` or `hasRef` |
| `performance` | subset | `now`, `timeOrigin` |
| `global` | real | Same object as `globalThis` |
| `fetch`, `navigator`, `URLSearchParams`, `EventTarget`, `Event`, `AbortController`, `Blob`, streams, `WebSocket` and the other web classes Node has | absent | `undefined`. With tracing on, 24 of them become counting getters that return `undefined`, so `name in globalThis` is true |

`node:*` modules. A shim exports Node's full list of names; each name it does not
implement is an inert stand-in.

| Module | State | Implemented |
|---|---|---|
| `fs` | subset | `readFileSync`, `existsSync`, `readdirSync` (`withFileTypes`), `statSync`, `lstatSync`, `realpathSync`. Every other export, writes and `fs.promises` included, is inert |
| `path` | subset | POSIX: `sep`, `delimiter`, `normalize`, `join`, `resolve`, `dirname`, `basename`, `extname`, `isAbsolute`, `relative`, `parse`, `format`, `posix`. `win32` inert |
| `url` | subset | `URL`, `fileURLToPath`, `pathToFileURL` |
| `crypto` | subset | `getRandomValues`, `randomBytes`, `randomUUID`, `webcrypto` |
| `os` | subset | `EOL`, `platform`, `tmpdir` (builder `TMPDIR`, else `/tmp`), `homedir` (builder `HOME`, else `''`) |
| `util` | subset | `inspect` (the console's), `inherits`, `promisify`, `deprecate` (no warning), `debuglog` (no-op), `format`, `TextEncoder`, `TextDecoder`, `types.isUint8Array` |
| `events` | subset | The module is `EventEmitter`. Listed in the comment above its section in `src/js/09_node.js`. `once`, `on`, `getEventListeners`, `addAbortListener`, `EventEmitterAsyncResource` inert |
| `buffer` | subset | `Buffer`, `constants.MAX_LENGTH` |
| `async_hooks` | subset | `AsyncLocalStorage`: `run`, `exit`, `getStore`, `enterWith`, `disable`, `bind`, `snapshot` |
| `tty` | subset | `isatty` (always false) |
| every other builtin | inert | `process`, `timers`, `path/posix`, `util/types`, `assert`, `stream`, `fs/promises`, `module`, `worker_threads`, `http` and the rest of Node 24's list |

Inert means: importable and readable, `typeof` works, nested reads work. A call or `new`
throws `compact-engine: <name> is not available` with code `ERR_ENGINE_UNAVAILABLE`. An
inert module's default is a plain object, so `class X extends require('stream')`
throws; an inert named export is a function, so `extends` on it works. An unknown
`node:x` is `ERR_UNKNOWN_BUILTIN_MODULE`.

No property path from `globalThis` reaches `Deno.core` or an op. The engine's own code
writes no file, opens no socket and spawns no process; the `clippy.toml` bans enforce
this, not a runtime check.

## Differences from Node

Each holds in the code today; a spec relying on the Node side will fail.

- `node:process`, `node:timers`, `node:path/posix` and the other unshimmed builtins are
  inert, although `process`, `setTimeout` and `path.posix` work.
- Timer and immediate handles have no `ref`, `unref` or `hasRef`.
- `process.on(...)` listeners never run: no `exit`, `uncaughtException` or
  `unhandledRejection` events. `process.listenerCount` is absent.
- `process.exit`, `abort`, `kill`, `chdir` and writing `exitCode` throw
  `ERR_ENGINE_UNAVAILABLE`. `process.memoryUsage()` returns zeros.
- `process.env` holds only what the builder set: no host variables.
- `os.tmpdir()` reads only `TMPDIR`; `os.homedir()` is `''` without `HOME`.
- `console` has no `table`, `dir`, `group`, `time`, `count` or `assert`. Values print
  through a small inspect, not Node's `util.inspect`. `util.inspect('s')` gives `s`,
  unquoted.
- `require` of an ES module or a `.ts` file throws `ERR_REQUIRE_ESM`; Node 24 loads
  both.
- A CommonJS frame names its file by `file:` URL; Node prints the plain path.
- A failed dynamic `import()` always reaches JS with code `ERR_MODULE_NOT_FOUND`; the
  message keeps the real reason. A static import keeps the real code.
- TypeScript loads where Node 24's strip-only mode refuses: enums, runtime namespaces
  and parameter properties work. Against vitest, as against Node: no import elision and
  no decorators.
- Source maps never apply under `node_modules`; Node's `--enable-source-maps` maps the
  runtime's frames too.
- `Buffer` has no `ucs2` or `utf16le` encoding (`ERR_UNKNOWN_ENCODING`), and only the
  unsigned integer readers and writers.
- `URL` has no setters and no `searchParams`; `URLSearchParams` is absent.
- `crypto.subtle` is absent; `node:crypto` hashing (`createHash`, ...) is inert.
- `node:fs` reads only. Its errors carry `ENOENT`, `EACCES`, `EISDIR`, `ENOTDIR` or
  `EIO`; a symlink loop is `EIO`, not `ELOOP`.
- `events`: listeners live under a symbol (no `_events`), the leak warning has no
  `(node:PID)` prefix, and `captureRejections` cannot be turned on.
- `globalThis` has one extra own key, `Symbol(compact-engine.internal)`.

## Limits and failures

| Event | Outcome |
|---|---|
| A script loops forever, or an interval never stops | `InterruptHandle::terminate()` ends the call driving it with `Terminated`, and every later call returns `Terminated`. Tested with the spin at module top level, in a dynamic import, after an `await`, in a called export, in a timer and in an interval: no queued callback ran after it |
| A `call`'s promise never settles | `Unsettled` once the event loop is idle |
| A top-level await never settles | `Script`, kind `Uncaught`, message `Top-level await promise never resolved` |
| An exception in a callback, or an unhandled rejection | The call driving the event loop returns `Script`, kind `Uncaught`, before later timers run. The runtime stays usable: `run_event_loop` resumes them |
| A rejection during a `call` that is not the call's own | That `call` fails, even when its own promise resolved |
| A rejection from a script or a sync `call` | Surfaces from the next call that drives the event loop |
| A `ModuleHook` or `ConsoleSink` panics | JS error with code `ERR_ENGINE_CALLBACK_PANIC`; the process lives |
| The `spawn` closure panics | `EngineError::Panicked` from `join` |

Process aborts, every runtime with it:

- A consumer op panics.
- A consumer op blocks on the tokio runtime while the engine drives it.
- An op meets an `op_state()` borrow the caller still holds.
- The JS heap is exhausted: V8's fatal out-of-memory error.
- A TypeScript or CommonJS file with a long flat operator chain (`1 + 1 + ...`)
  overflows swc's stack. In a debug build, 100,000 terms load and 300,000 abort. Plain
  JavaScript is not affected: V8 runs 1,000,000 terms.

Size and nesting:

- A source over `v8::String::MAX_LENGTH` bytes fails with `ERR_STRING_TOO_LONG`, through
  `import`, `require` and `readFileSync(path, 'utf8')`.
- TypeScript nested deeper than 2,500 brackets is a load error,
  `ERR_ENGINE_NESTING_TOO_DEEP`. A CommonJS file that deep keeps only its default
  export. The count runs over raw bytes, strings and comments included.

## Determinism

The caller controls `process.env`, `argv`, `cwd`, the project root, resolution
conditions, built-in modules, the hook, and the files on disk. From the host:

| Source | Reaches JS as |
|---|---|
| Wall clock | `Date`, `performance.timeOrigin` |
| Monotonic clock | `performance.now`, `process.hrtime` |
| OS entropy | `crypto.getRandomValues`, `randomUUID`, `randomBytes` |
| V8's own seed | `Math.random`, different on each run |
| Process `TZ` and locale | `Date` and `Intl` |
| Build target | `process.platform`, `process.arch` |

The engine makes the same number of `getRandomValues` calls as Node on the pinned
runtimes, and one runtime prints the same bytes on four concurrent threads.

## Pinned versions

| Crate | Pin | Why exact |
|---|---|---|
| `deno_core` | `=0.413.0` | 0.x: its API changes every release, and the engine relies on its event-loop, error and termination behaviour |
| `deno_error` | `=0.7.1` | The op error type `deno_core` 0.413.0 is built on |
| `deno_ast` | `=0.53.3` | CommonJS export analysis and the transform config; its swc must be the stripper's |
| `swc_ts_fast_strip` | `=36.0.0` | The stripper `deno_ast` 0.53.3 pins; any other version builds a second swc |
| `v8` | 150.4.0, from `Cargo.lock` | V8 15.0.245.2, the version `deno_core` 0.413.0 selects |

The `v8` crate downloads a prebuilt V8 archive from github.com at build time, unless
`RUSTY_V8_ARCHIVE` names a local copy. Only Linux x86_64 is tested; macOS, Windows and
aarch64 are not.

Moving the `deno_core` pin:

- `host::tests::the_registered_ops_equal_the_reviewed_list` fails on any new or removed
  op. Review each new op for host access before updating the list.
- Move `deno_error` to the version the new `deno_core` uses.
- Move `deno_ast` and `swc_ts_fast_strip` together, to the stripper version `deno_ast`
  pins.
- Rerun the whole suite: termination, dynamic-import error codes and error properties
  rest on `deno_core` internals that the interrupt, module and API tests pin.

## Tests

```sh
for pin in pin-0.21 pin-0.19 pin-0.16; do
  npm ci --ignore-scripts --prefix crates/compact-engine/tests/fixtures/$pin
done
cargo test -p compact-engine
```

- From the repo root. The exit tests need the three pinned runtime installs; without
  them they fail with the `npm ci` command to run. CI runs the same installs before
  `cargo test --workspace`.
- Expected output comes from Node 24.15.0 or vitest 5.0.1, never from the engine, and no
  test spawns Node. Unit-test values that have no `.out` file carry Node's value in a
  comment.
- [`tests/fixtures/README.md`](tests/fixtures/README.md) has the compile, install and
  bless commands for the exit test, and links each fixture directory's README.
- `tests/limits.rs` reads sparse files just over V8's string limit; run alone it peaks
  at about 600 MB resident.
