# compact-engine

An embedded V8 that runs JavaScript and TypeScript with no Node process. It loads the
compiler's emitted `contract/index.js`, the project's installed
`@midnightntwrk/compact-runtime-v1` and its wasm, and a project's own modules. Not
published: the Rust tools built on it ship as binaries.

It is a library and nothing more:

- No spec runner: no `describe`, `it` or `expect`. That is [`compact-test`](../compact-test).
- No simulator. That is [`compact-simulate`](../compact-simulate).
- No CLI.
- Not a sandbox: JS reads any file the process can read, and consumer ops run with the
  embedder's rights.

An unmodified compiled contract, its runtime and the runtime's wasm print the same bytes
as Node 24.15.0 for each pinned runtime:

| Compiler | Runtime | Result |
|---|---|---|
| 0.38.0 | `@midnightntwrk/compact-runtime-v1` 0.23.0 | identical to Node |
| 0.36.0 | `@midnight-ntwrk/compact-runtime` 0.21.0 | identical to Node |
| 0.34.0 | 0.19.0 | identical to Node |
| 0.31.0 | 0.16.0 | identical to Node |
| 0.36.0 | 0.16.0 | Node's version-mismatch error |

Used by [`compact-test`](../compact-test) and [`compact-simulate`](../compact-simulate).
Planned users: [`compact-profile`](../compact-profile),
[`compact-deploy`](../compact-deploy).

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

From a Compact contract to its output. `tests/fixtures/Counter.compact`:

```compact
import CompactStandardLibrary;

export ledger n: Counter;

export circuit inc(): [] {
  n.increment(1);
}

export circuit incOnce(): [] {
  assert(n.read() < 1, "already incremented");
  n.increment(1);
}
```

The example runs the 0.36.0 pin. The compiler's JavaScript is committed as
`pin-0.21/contract/index.js`, beside an install of the runtime it targets. From
`tests/fixtures`:

```sh
compact compile +0.36.0 --skip-zk Counter.compact out
```

`tests/fixtures/pin-0.21/example.ts` builds the initial state, calls `inc` and prints the
ledger:

```ts
import {
  createCircuitContext,
  createConstructorContext,
  dummyContractAddress,
} from '@midnight-ntwrk/compact-runtime';
import { Contract, ledger } from './contract/index.js';

const coinPublicKey = '00'.repeat(32);
const contract = new Contract({});
const { currentContractState } = await contract.initialState(
  createConstructorContext({}, coinPublicKey),
);
const { context } = await contract.circuits.inc(
  createCircuitContext({
    circuitId: 'inc',
    contractAddress: dummyContractAddress(),
    coinPublicKeyOrZswapState: coinPublicKey,
    contractState: currentContractState.data,
    privateState: {},
  }),
);
const { state } = context.callContext.currentQueryContext;
console.log(`n = ${ledger(state).n}`);
```

The engine strips the types and runs it. Node prints the same line. The block needs the
`npm ci` install from [tests](#tests), so `tests/example.rs` runs it and the doc test only
compiles it.

```rust,no_run
use std::path::Path;

use compact_engine::{Console, EngineError};

fn main() -> Result<(), EngineError> {
    let output = compact_engine::run(|builder| {
        let mut runtime = builder
            .project_root(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pin-0.21"))
            .console(Console::Capture)
            .build()?;
        runtime.run_main_module(Path::new("example.ts"))?;
        Ok::<_, EngineError>(runtime.take_output())
    })??;
    assert_eq!(output.stdout, "n = 1\n");
    Ok(())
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
| Serve TypeScript as a built-in module | `strip_types(name, source)`, on any thread, then `builtin_module` |
| Tell a Node builtin from a package name | `is_node_builtin(specifier)`: `fs`, `node:fs` and `node:test` are; `test` is not |
| Run pending timers | `run_event_loop()` |
| Read a value back | `value_json`, `value_string`, `value_bytes`, `deserialize::<T>` |
| Read console output | `Console::Capture`, then `take_output()` |
| Stop a runaway script | `interrupt_handle()` on the JS thread, `terminate()` from any thread |
| See what JS touched | `RuntimeBuilder::trace(true)`, then `trace()`; advisory, see below |
| Reach `deno_core` directly | `with_js_runtime(\|js\| ...)`; the engine's guarantees end there, see its doc. `f` must not drive the event loop: timers fire only under the engine's own loop-driving calls, so such a drive with a timer pending never returns |
| Handle an error | match `EngineError`; `Script(ScriptError)` carries `kind`, `name`, `message`, `code`, `stack`, `frames`, `cause` |

Errors:

- `ScriptError.kind` is `Load` when resolving, reading, transforming, parsing, linking or
  compiling a module failed, and `Uncaught` for anything JS threw or rejected after that.
- `code` holds an engine or resolver code such as `ERR_MODULE_NOT_FOUND`. A `code` set by
  plain assignment is not carried; one listed under the shared
  `Symbol.for('errorAdditionalPropertyKeys')` key is. So a `code` does not prove the
  engine raised the error.
- An `AggregateError` keeps only its outer error.
- `Failed`: an earlier script error left the runtime unable to run; see
  [limits](#limits-and-failures).
- `NestedRuntime`: a call that drives the event loop ran inside another tokio runtime's
  context; see [threads](#threads).

Values across the boundary:

- `Arg::Json` objects and arrays arrive as ordinary JS objects and arrays. An integer
  within 2^53 - 1 either way, and any float, arrives as a `Number`; a larger integer
  arrives as an exact `BigInt`.
- `deserialize::<T>` reads through the value's JSON form and checks it against `T`: an
  integer out of range, a fraction for an integer type or a number for a `bool` is
  `Convert`, never cast. So are `NaN`, `Infinity`, a `BigInt` beyond `i64`/`u64`, a
  symbol, a function, bytes (read them with `value_bytes`), nesting deeper than 128 and
  a value of more than 1,000,000 nodes (see [limits](#limits-and-failures)). A `BigInt`
  within `i64`/`u64` reads as an integer. Two edges: `-0` reads as `0`, so an `f64`
  target loses its sign; an `f64` target rounds an integer past 2^53.
- `deserialize` also refuses an object whose state is not in its own keys: a `Map`,
  `Set`, `WeakMap`, `WeakSet`, `Date`, `RegExp`, `Error`, `Promise`, boxed primitive or
  `SharedArrayBuffer`. A class instance reads as its own enumerable keys.
- The trace is advisory: the recorder is reachable from JS, so a script can add entries
  and reach a shim without one.

Builder settings:

| Setting | Default | Rule |
|---|---|---|
| `project_root` | none: `build` fails | Absolute directory. Relative main paths and bare imports from built-in modules resolve from it |
| `cwd` | the project root | Absolute, an existing directory. `process.cwd()` and the base of relative `node:fs` paths |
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
| `builtin_module(specifier, source)` | Serves an ES module for imports of exactly `specifier`, at `engine:<specifier>` | Fixed at `build`. Its bare imports resolve from the project root. A `./` or `../` import from it names the registered built-in at the joined path, never a file: `.js` names the `.ts` built-in when no `.js` one exists, and nothing else is guessed. A join that leaves the first `/` segment of the name, holds `?`, `#` or `%`, has an empty segment or ends in `/`, `.` or `..`, or names no built-in fails with `ERR_UNSUPPORTED_RESOLVE_REQUEST`, as does a relative import from a name with no `/` |
| `module_hook(impl ModuleHook)` | Sees every import, dynamic import and `require` after Node resolution, and may substitute a built-in module or a URL | Runs once per request; its result is not resolved or hooked again. A relative import from a built-in reaches it with the joined `engine:` URL. Not called for the main module or `import`. A panic in it fails that import with a JS error, code `ERR_ENGINE_CALLBACK_PANIC` (`ERR_MODULE_NOT_FOUND` for a dynamic import) |
| `extension(Extension)` | Adds a `deno_core` extension and its ops | See below |
| `Console::Custom(Box<dyn ConsoleSink>)` | Receives each console write with its stream | Runs on the JS thread and may borrow `op_state()`. A panic in it becomes a JS error with code `ERR_ENGINE_CALLBACK_PANIC` |
| `op_state()` | Per-runtime state ops read | Put consumer state in after `build`. Hold no borrow across another engine call |
| `Deno.core.setReportExceptionCallback`, `setUnhandledPromiseRejectionHandler` | An extension script may set them; the engine sets neither | With them set, an uncaught error no longer ends the call driving the loop, and a microtask throw during a module's evaluation no longer fails the runtime. Do not return `true` for a main module's own evaluation error: load the module with `import()` from main code instead |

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
- A thread name with a NUL byte is refused with `EngineError::Spawn`; the next `spawn`
  works.
- JS threads have a 64 MiB stack: swc's recursion needs it.
- Each runtime has its own resolver, `package.json` cache, conditions and host state.
- Drive a runtime from synchronous code on its JS thread. `run_main_*`, `import`, `call`
  and `run_event_loop` return `NestedRuntime` while another tokio runtime's context is
  entered (inside its `block_on`, or under an `enter` guard). `execute_script` still
  works there, and dropping a runtime there does not panic.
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
  symlink loop is not found. An unparsable `package.json` is
  `ERR_INVALID_PACKAGE_CONFIG`.
- Not found is `ERR_MODULE_NOT_FOUND` for `import` and `MODULE_NOT_FOUND` for `require`,
  as in Node.
- A file to load must be a regular file: a FIFO or a device is refused with
  `ERR_MODULE_NOT_FOUND` ("not a regular file"). The path is checked before it is
  opened. On Unix the opened handle is checked too, so a file swapped for a FIFO in
  between is refused without blocking; elsewhere the check is by path only.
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
- Class fields keep define semantics in both passes (`x!: T` is an own property). That
  is vitest's behaviour when the project's tsconfig `target` is ES2022 or later; the
  engine reads no tsconfig.
- No import elision: a type imported without `type` fails at link with V8's error.
- Decorators, and any other syntax swc cannot parse, are a load error with code
  `ERR_INVALID_TYPESCRIPT_SYNTAX` and the `file:line:col` of each diagnostic.
- `require` of a `.ts` file throws `ERR_REQUIRE_ESM`.
- `strip_types(name, source)` is the first pass alone, for built-in module sources: the
  output keeps every byte offset, and a source that needs the transform, nests past the
  guard or does not parse is `EngineError::TypeScript`.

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
| `structuredClone` | real | V8's serializer. `transfer` takes `ArrayBuffer`s: they are copied into the clone, then detached. Every listed buffer is checked before any is detached. Failures are `DOMException` `DataCloneError` |
| `console` | subset | `log`, `info`, `debug` to stdout; `warn`, `error`, `trace` to stderr. Format `%s %d %i %f %j %o %O %c %%` |
| `process` | subset | `env` (values stored as strings), `argv`, `platform`, `arch`, `version` (`v24.15.0`), `versions.node`, `release.name`, `cwd()`, `nextTick`, `hrtime`, `hrtime.bigint`, `memoryUsage` (zeros), `emitWarning`, `stdout.write`, `stderr.write` (`isTTY` false). `on`, `once`, `off` accept listeners that never run; `emit` returns false. `exit`, `abort`, `kill`, `chdir` inert; `exitCode` reads `undefined`, a write throws |
| `Buffer` | subset | `from`, `alloc`, `allocUnsafe`, `concat`, `isBuffer`, `byteLength`, `compare`, `new Buffer(...)`; `toString`, `toLocaleString`, `equals`, `compare`, `copy`, `slice`, `write`, `fill`, `indexOf`, `lastIndexOf`, `includes`, `toJSON`, unsigned 8, 16, 32 and 64-bit reads and writes. Node's argument checks and codes. Encodings `utf8`, `hex`, `base64`, `base64url`, `latin1`/`binary`, `ascii` |
| `TextEncoder`, `TextDecoder` | subset | UTF-8 only; `fatal`, `ignoreBOM` and `decode(chunk, { stream: true })` |
| `atob`, `btoa` | real | |
| `DOMException` | real | Legacy `code` and the 25 `*_ERR` constants |
| `URL` | subset | constructor, `canParse`, read-only `href`, `protocol`, `username`, `password`, `host`, `hostname`, `port`, `pathname`, `search`, `hash`, `origin`, `toString`, `toJSON`. No setters, no `searchParams` |
| `crypto` | subset | `getRandomValues` (65,536 bytes at most), `randomUUID`. No `subtle` |
| `setTimeout`, `setInterval`, `setImmediate`, their `clear*` | subset | A timer handle is a `Timeout` with `ref`, `unref`, `hasRef`, `refresh`, `close`; an immediate is an `Immediate` with `ref`, `unref`, `hasRef`. An unref'd one does not keep the event loop running. A callback's `this` is its handle |
| `performance` | subset | `now`, `timeOrigin` |
| `global` | real | Same object as `globalThis` |
| `fetch`, `navigator`, `URLSearchParams`, `EventTarget`, `Event`, `AbortController`, `Blob`, streams, `WebSocket` and the other web classes Node has | absent | `undefined`. With tracing on, 24 of them become counting getters that return `undefined`, so `name in globalThis` is true |

`node:*` modules. A shim exports Node's full list of names; each name it does not
implement is an inert stand-in. Where Node gives two names one object, so does the
engine.

| Module | State | Implemented |
|---|---|---|
| `fs` | subset | `readFileSync`, `existsSync`, `readdirSync` (`withFileTypes`, `recursive`; a `Dirent` has `parentPath`), `statSync`, `lstatSync` (`size`, `mtimeMs`, `mtime`, the `is*` checks, `throwIfNoEntry`), `realpathSync`. `bigint: true` and `encoding: 'buffer'` throw `ERR_ENGINE_UNAVAILABLE`. Every other export, writes and `fs.promises` included, is inert |
| `path`, `path/posix` | subset | One object. POSIX: `sep`, `delimiter`, `normalize`, `join`, `resolve`, `dirname`, `basename`, `extname`, `isAbsolute`, `relative`, `parse`, `format`, `posix`. `win32` inert |
| `url` | subset | `URL`, `fileURLToPath`, `pathToFileURL` |
| `crypto` | subset | `getRandomValues`, `randomBytes`, `randomUUID`, `webcrypto` |
| `os` | subset | `EOL`, `platform`, `tmpdir` (builder `TMPDIR`, else `/tmp`), `homedir` (builder `HOME`, else `''`) |
| `util`, `sys` | subset | One object. `inspect` (the console's), `inherits`, `promisify`, `deprecate` (no warning), `debuglog` (no-op), `format`, `TextEncoder`, `TextDecoder`, `types` |
| `util/types` | subset | `util.types`: `isUint8Array` |
| `events` | subset | The module is `EventEmitter`. Listed in the comment above its section in `src/js/09_node.js`. `once`, `on`, `getEventListeners`, `addAbortListener`, `EventEmitterAsyncResource` inert |
| `buffer` | subset | `Buffer`, `atob` and `btoa` (the globals), `constants.MAX_LENGTH`, `kMaxLength`, `INSPECT_MAX_BYTES` (50, not read by the engine's inspect) |
| `async_hooks` | subset | `AsyncLocalStorage` (options `defaultValue`, `name`): `run`, `exit`, `getStore`, `enterWith`, `disable`, `bind`, `snapshot` |
| `tty` | subset | `isatty` (always false) |
| `timers` | subset | The global `setTimeout`, `setInterval`, `setImmediate` and their `clear*`. `promises` inert |
| `process`, `console` | subset | The globals themselves. A name the global lacks is inert as a named import and absent on the default export |
| every other builtin | inert | `timers/promises`, `assert`, `stream`, `string_decoder`, `fs/promises`, `module`, `worker_threads`, `http` and the rest of Node 24's list: 56 of its 72 names |

Inert means: importable and readable, `typeof` works, nested reads work. A call or `new`
throws `compact-engine: <name> is not available` with code `ERR_ENGINE_UNAVAILABLE`. An
inert module's default is a plain object, so `class X extends require('stream')`
throws; an inert named export is a function, so `extends` on it works. An unknown
`node:x` is `ERR_UNKNOWN_BUILTIN_MODULE`.

No property path reaches `Deno.core` or an op from `globalThis`, a builtin module,
`import.meta`, a timer or immediate handle, a shim instance, a CommonJS `require` or an
error the engine throws. The bootstrap scripts are strict, so a sloppy callback's
`caller` is `null`, as in Node.

The engine's own code writes no file, opens no socket and spawns no process. No runtime
check enforces this: the `clippy.toml` bans cover the std, tokio and `deno_core` calls
they list.

## Differences from Node

Each holds in the code today; a spec relying on the Node side will fail.

Host:

- `node:process` and `node:console` are the globals, so the default export lacks what
  the global lacks (`process.umask`, `console.table`); a named import of such a name is
  an inert stand-in. Node's objects have every member. `node:sys` prints no deprecation
  warning, and neither does `new Buffer(...)`.
- `refresh()` of a timer that already fired throws `ERR_ENGINE_UNAVAILABLE`; Node runs
  it again. A handle has no numeric id: `+handle` is `NaN` and `clearTimeout(+handle)`
  clears nothing.
- Unref'd timers and immediates differ from Node in three cases:
  - a top-level `await` on a promise only an unref'd timer settles waits for the timer;
    Node exits with code 13 and runs nothing more;
  - the same promise returned from a `call`ed export gives `Unsettled` without waiting;
  - an unref'd immediate runs after a 5 ms timer pending beside it; Node runs it first.
- A throwing timer callback's error is returned only after more user code has run (see
  [limits](#limits-and-failures)); Node stops at the throw.
- `process.on(...)` listeners never run: no `exit`, `uncaughtException` or
  `unhandledRejection` events. `process.listenerCount` is absent.
- `process.exit`, `abort`, `kill`, `chdir` and writing `exitCode` throw
  `ERR_ENGINE_UNAVAILABLE`. `process.memoryUsage()` returns zeros.
- `process.env` holds only what the builder set: no host variables.
- `os.tmpdir()` reads only `TMPDIR`; `os.homedir()` is `''` without `HOME`.
- `console` has no `table`, `dir`, `group`, `time`, `count` or `assert`. Values print
  through a small inspect, not Node's `util.inspect`. `util.inspect('s')` gives `s`,
  unquoted.
- `Buffer` has no `ucs2` or `utf16le` encoding (`ERR_UNKNOWN_ENCODING`), and only the
  unsigned integer readers and writers. It is a class: `Buffer(...)` without `new`
  throws a `TypeError`, where Node runs it as `new Buffer(...)`.
- `TextDecoder` keeps or drops a U+FEFF differently from Node when it directly follows
  invalid bytes, a `fatal` throw or an unfinished stream.
- `URL` has no setters and no `searchParams`; `URLSearchParams` is absent.
- `crypto.subtle` is absent; `node:crypto` hashing (`createHash`, ...) is inert.
- `node:fs` reads only. Its errors carry `ENOENT`, `EACCES`, `EISDIR`, `ENOTDIR`,
  `EINVAL` or `EIO`:
  - a symlink loop is `EIO`, not `ELOOP`;
  - a path holding a NUL byte is `EIO`; Node throws `ERR_INVALID_ARG_VALUE`;
  - a file that is not a regular file is `EINVAL`; Node blocks on a FIFO and reads
    `/dev/null` as empty;
  - a file name that is not UTF-8, given as a `Buffer`, is `ENOENT`; Node reads it;
  - a file descriptor number is `ERR_INVALID_ARG_TYPE`; Node reads the descriptor.
- `events`: listeners live under a symbol (no `_events`), the leak warning has no
  `(node:PID)` prefix, and `captureRejections` cannot be turned on.
- `globalThis` has one extra own key, `Symbol(compact-engine.internal)`.

Modules:

- A `.js` file with `import`, `export` or top-level `await` and no `"type"` in scope is
  a `SyntaxError`; Node detects the syntax and loads it as an ES module, with a warning.
- An extensionless file inside a `"type": "module"` scope fails to load; Node loads it
  as an ES module.
- A package cannot import or require itself by its own name through `exports`; Node
  resolves it.
- A query or fragment does not make a new instance: `./q.mjs?a=1` and `./q.mjs?a=2` are
  one module; in Node, two.
- `require('pkg/lib/x')` stops at the nearest `node_modules/pkg`, even when it lacks the
  file, with `MODULE_NOT_FOUND`; Node walks on to an outer `node_modules`.
- An `imports` target naming a builtin (`"#fs": "fs"`), also under a condition, fails
  to load; Node gives the builtin.
- A package under `node_modules` with no `package.json` takes an outer
  `"type": "module"`; Node stops the scope at `node_modules` and loads CommonJS.
- `import.meta.resolve` throws a `TypeError` with no `code` for a missing file or
  package; Node returns the URL of a missing file and throws `ERR_MODULE_NOT_FOUND` for
  a missing package.
- Percent escapes in a subpath matched by an `exports` pattern are not decoded:
  `pkg/%61` does not find `a`; Node does.
- `"type": 5` or `"main": 7` in a `package.json` loads; Node refuses it with
  `ERR_INVALID_PACKAGE_CONFIG`.
- `require` of an ES module or a `.ts` file throws `ERR_REQUIRE_ESM`; Node 24 loads
  both.
- `module` has no `children`, `paths` or `require`, and `require` of a non-string or an
  empty string fails with a resolver error, not Node's argument codes.
- The CommonJS export analysis can find names Node's does not:
  `module.exports = { kind: 'cjs' }` gives a named `kind` export here, not in Node.
- A CommonJS frame names its file by `file:` URL; Node prints the plain path.
- A failed dynamic `import()` always reaches JS with code `ERR_MODULE_NOT_FOUND`; the
  message keeps the real reason. A static import keeps the real code.
- Source maps never apply under `node_modules`; Node's `--enable-source-maps` maps the
  runtime's frames too.

TypeScript:

- It loads where Node 24's strip-only mode refuses: enums, runtime namespaces and
  parameter properties work.
- Against vitest, as against Node: no import elision and no decorators.
- Against vitest (4.1.10 measured for this item and the next), which loads each of
  these:
  - `export = x` and `import fs = require('node:fs')` pass the transform and then throw
    `ReferenceError: module is not defined` or `require is not defined`;
  - `import './helper'` with no extension is `ERR_MODULE_NOT_FOUND`;
  - `import data from './data.json'` without `with { type: 'json' }` is
    `ERR_IMPORT_ATTRIBUTE_MISSING`.
- Class fields always keep define semantics. With a tsconfig `target` below ES2022,
  vitest erases `x!: number` and `y?: number`, so a subclass sees the values a base
  constructor set; the engine redefines them as `undefined`.

## Limits and failures

| Event | Outcome |
|---|---|
| A script loops forever, or an interval never stops | `InterruptHandle::terminate()` ends the call driving it with `Terminated`, and every later call returns `Terminated`. Tested with the spin at module top level, in a dynamic import, after an `await`, in a called export, in a timer and in an interval: no queued callback ran after it |
| A `call`'s promise never settles | `Unsettled` once the event loop is idle |
| `deserialize` meets more than 1,000,000 nodes: array elements (holes included), object entries and scalars | `Convert`, naming the limit. An array whose length alone is over is refused before it is read, so `new Array(2 ** 32 - 1)` costs nothing. The budget bounds nodes, not bytes: a string is copied at every reference, so 1,000 references to one 1 MB string read as about 1 GB. `terminate()` stops the walk within 4,096 nodes |
| A throw or rejection in a `call`; an exception in a timer, immediate or `nextTick` callback; an unhandled rejection | The call driving the event loop returns `Script`, kind `Uncaught`; for a timer, immediate or `nextTick` exception and an unhandled rejection, only when no consumer extension set the core error callbacks (see [extension points](#extension-points)). The runtime stays usable: the next call that drives the loop resumes the work still queued. An interval whose callback threw keeps firing. Promise jobs queued behind a throwing microtask are dropped. A timer callback's exception is returned late: first the `nextTick` callbacks, promise jobs and immediates the thrower queued run, and so do the other timers due in that turn. If a second timer in that turn throws, its error comes from the next call that drives the loop. Node stops at the first throw |
| An error before a main or side module finishes evaluating (such as a throwing microtask with other jobs queued behind it), or a top-level await that never settles, dynamic imports included | The runtime fails. Exception: with the core error callbacks set, a throwing microtask goes to the callback and the module finishes loading. The call that meets it returns the first error `deno_core` reports (`Top-level await promise never resolved` for a stall); every later call that runs JS returns `Failed` at once, runs no JS and prints nothing. A terminate still makes them return `Terminated` |
| A module that threw at top level is imported again | `Script`, kind `Uncaught`, on every import |
| A rejection during a `call` that is not the call's own | That `call` fails, even when its own promise resolved |
| A rejection from a script or a sync `call` | Surfaces from the next call that drives the event loop |
| 100,000 rejections left unhandled in one turn | One `Script` error, `RangeError: Maximum call stack size exceeded` with no frames; the other rejections are dropped. 10,000 report the first rejection |
| A `ModuleHook` or `ConsoleSink` panics | JS error with code `ERR_ENGINE_CALLBACK_PANIC`; the process lives |
| The `spawn` closure panics | `EngineError::Panicked` from `join` |
| A loop-driving call inside another tokio runtime's context | `NestedRuntime` |
| `process.stdout.write` under `Console::Inherit` into a pipe nobody reads | Blocks the JS thread until the pipe drains; `terminate()` does not interrupt it. The engine's own file reads refuse anything but a regular file. On Unix they cannot block: the opened handle is checked. Elsewhere the check is by path, so a file swapped for a FIFO after the check can block |

Process aborts, every runtime with it:

- A consumer op panics.
- A consumer op blocks on the tokio runtime while the engine drives it.
- An op meets an `op_state()` borrow the caller still holds.
- The JS heap is exhausted: V8's fatal out-of-memory error.
- swc overflows the JS thread's stack on a TypeScript or CommonJS file nested deeply
  without brackets (below). An ES module in plain JavaScript does not pass through swc:
  1,000,000 terms of `1 + 1 + ...` load as `.mjs`.

Memory outside V8's heap has no bound: `readFileSync` reads a file of any size whole,
so does a source map when an error's stack is mapped, and `Console::Capture` keeps
every write until `take_output`.

Size and nesting:

- A source over `v8::String::MAX_LENGTH` bytes fails with `ERR_STRING_TOO_LONG`, through
  `import`, `require` and `readFileSync(path, 'utf8')`.
- TypeScript nested deeper than 2,500 brackets is a load error,
  `ERR_ENGINE_NESTING_TOO_DEEP`. A CommonJS file that deep keeps only its default
  export. The count runs over raw bytes, strings and comments included.
- Nesting without brackets is not counted. Measured in a debug build, each shape as
  `.ts` and as `.cjs` alike (`.ts` only where marked); "RangeError" is V8's catchable
  load error, "abort" is a stack overflow that ends the process:

| Shape | 3,000 levels | 10,000 | 50,000 |
|---|---|---|---|
| `a => a => ... 1` | RangeError | abort | abort |
| `type N = Array<Array<...>>` (`.ts`) | loads | abort | abort |
| `l0: l1: ... {}` | loads | abort | abort |
| `t ? 1 : t ? 1 : ... 0` | loads | loads | abort |
| `v0 = v1 = ... = 1` | loads | RangeError | abort |
| `else if` chain; member chain and template (`.ts`) | loads | RangeError | RangeError |
| unary chain | loads | loads | RangeError |
| comma chain; type union (`.ts`) | loads | loads | loads |
| `1 + 1 + ...` | 100,000 terms load, 300,000 abort | | |

## Determinism

The caller controls `process.env`, `argv`, `cwd`, the project root, resolution
conditions, built-in modules, the hook, and the files on disk. These settings bind a
script only until it rewrites them: the `config` of the registry under
`Symbol.for('compact-engine.internal')` stays writable from JS, so setting
`config.cwd` moves `process.cwd()` and relative `node:fs` paths, and setting
`config.env.TMPDIR` moves `os.tmpdir()`. From the host:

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
`RUSTY_V8_ARCHIVE` names a local copy. That download is the `v8` crate's own and is not
verified: its build script records the URL, not a hash. CI checks the archive's SHA-256
against the hash `.github/workflows/rust.yml` holds for each `v8` version before using
it. Only Linux x86_64 is tested; macOS, Windows and aarch64 are not.

`cargo test --workspace` builds `serde_json` with `preserve_order`, `float_roundtrip` and
`raw_value`, which this crate's dependencies enable; a `cargo build -p` of a crate that
does not depend on the engine builds it without them, so a test can pass on a map key
order the shipped binary does not produce.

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
for pin in pin-0.23 pin-0.21 pin-0.19 pin-0.16; do
  npm ci --ignore-scripts --prefix crates/compact-engine/tests/fixtures/$pin
done
cargo test -p compact-engine
```

- From the repo root. The exit tests need the four pinned runtime installs; without
  them they fail with the `npm ci` command to run. CI runs the same installs before
  `cargo test --workspace`.
- Expected output comes from Node 24.15.0 or vitest 5.0.1, never from the engine, and no
  test spawns Node. Unit-test values that have no `.out` file carry Node's value in a
  comment.
- [`tests/fixtures/README.md`](tests/fixtures/README.md) has the compile, install and
  bless commands for the exit test, and links each fixture directory's README.
- `tests/limits.rs` makes sparse files just over V8's string limit, refused from their
  size before any read; run alone it peaks at about 115 MB resident.
