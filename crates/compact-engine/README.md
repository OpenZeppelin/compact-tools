# compact-engine

Planned: nothing is implemented yet. Built in phase 2 (Engine) of the Rust tooling
migration.

A library crate that runs JavaScript and TypeScript in an embedded V8, with no Node
process. It loads the compiler's emitted `contract/index.js` and
`@midnight-ntwrk/compact-runtime` from the project's own `node_modules`. It replaces no
TypeScript package. The crates that replace them run on it.

## Provides

| Part | Target |
|---|---|
| Engine | V8 through `deno_core` |
| Module loader | Node-style resolution: `node_modules` walk-up, `exports` and `imports` with conditions, `main` |
| CommonJS | `require`, the module wrapper, named exports for `import { x } from 'cjs'` |
| TypeScript | Types stripped at load; inline source maps, so errors point at `.ts` lines |
| WebAssembly | The runtime's wasm, read through `node:fs` or imported as an ES module |
| Host shims | The Node builtins and globals listed below |

The Rust API is not designed yet.

## Used by

| Crate | Phase | Runs |
|---|---|---|
| [`compact-test`](../compact-test) | 3 | Users' TypeScript spec files |
| [`compact-sim`](../compact-sim) | 4 | The simulator module inside the runner |
| [`compact-profile`](../compact-profile) | 5 | The profiler runner, moved into Rust |
| [`compact-deploy`](../compact-deploy) | 6 | A constructor or circuit, into a ledger intent |

## Known constraints

Measured on a prototype:

| Item | Version |
|---|---|
| `deno_core` | 0.413.0, exact pin |
| V8 | 15.0.245.2 (`v8` crate 150.4.0) |
| `deno_ast` | 0.53.3 |
| compactc | 0.36.0, `--skip-zk` |
| `@midnight-ntwrk/compact-runtime` | 0.21.0 |
| `@midnightntwrk/onchain-runtime-v4` | 4.0.0-rc.3 |

- Runs an unmodified compiled mock contract, the runtime and its wasm. Output is
  byte-identical to Node 24 on 9 of 9 steps. No child process is spawned.
- Stripped release binary: 50.9 MB. With TS stripping and a test runner's JS: 62.2 MB,
  85 more crates.
- Bootstrap (V8 plus shims): 6 to 9 ms.
- The runtime's Node entry reads its wasm through `node:fs`. Its `browser` entry imports
  it as an ES module. Both paths give identical output.
- Shims the contract specs need: `Buffer`, `TextEncoder`, `TextDecoder`,
  `crypto.getRandomValues`, `URL`, `process`, timers, `console`, and subsets of
  `node:fs`, `node:path`, `node:url`, `node:util`, `node:crypto` and `node:os`.
- `compact-runtime` itself calls `Buffer` on its shielded-coin and entry-point-hash paths.
- V8 is a prebuilt static library, downloaded from github.com at build time.
- `deno_core` 0.x changes its API between releases, so it stays on an exact pin.
- Differences from Node: `console` does not format objects as `util.inspect` does;
  `require()` of an ES module is not implemented; async failure locations land one line
  early.
- `deno_ast` drops an uninitialised `x!: T` class field. vitest's transformer likely
  keeps it as a define.

## Open

- TS stripper: `deno_ast` works. A strip-only tool and `oxc` were not tried.
- A run with strip-only import handling gave the same results, so strip-only may suffice
  for the dry specs. This is inferred; no strip-only build exists.
- CI cache or mirror for the V8 download.
- Which release platforms have a prebuilt V8 archive: unchecked. macOS, Windows and
  aarch64 are untested.

## Exit test

The prototype's check as a cargo test, on each pinned runtime: an unmodified compiled
contract, the runtime and its wasm produce the same output as Node.
