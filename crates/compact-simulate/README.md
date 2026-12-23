# compact-simulate

[`@openzeppelin/compact-simulator`](../../packages/simulator) embedded in
[`compact-test`](../compact-test): a spec that imports the package runs with no simulator
package installed. Spec files, simulators and witnesses stay unchanged. Not published.

- The API is the TypeScript package's: see its [README](../../packages/simulator/README.md)
  and [exports](../../packages/simulator/src/index.ts). This crate adds no API for specs.
- The embedded code is the package's TypeScript, not a port: one source tree, two ways
  to load it. The TypeScript package stays, and both must behave the same.
- The specs still need `@midnightntwrk/compact-runtime-v1` installed, at the version their
  contracts were compiled for. The package pins 0.23.0.

## Use

A spec imports the package as it does under vitest:

```ts
import { createSimulator } from '@openzeppelin/compact-simulator';
```

From the project directory, with no `@openzeppelin/compact-simulator` in `node_modules`:

```sh
compact-test
```

- The module's exports are the package's: 19 names, the live ones included.
- With no `@midnightntwrk/compact-runtime-v1` at or above the root, every file that
  imports the simulator fails at load: `TypeError: Cannot find package
  '@midnightntwrk/compact-runtime-v1' from <root>`.

## How the sources are embedded

| Built-in module | Source |
|---|---|
| `@openzeppelin/compact-simulator` | `export * from 'compact-simulate/internal/index.ts'` |
| `compact-simulate/internal/<path>` | `packages/simulator/src/<path>`, types erased in place |

- Every file under `packages/simulator/src` except `*.type-test.ts`: 24 sources, read
  at build time. A unit test fails when the list and the directory differ.
- Each source is its own built-in module. Its relative imports name the built-in at the
  joined path (`.js` names the `.ts` one), so the package name and every relative
  spelling of a file give one module instance.
- The types are stripped once per process, before any spec runs. Erasure keeps every
  line and column, so a stack frame names the `.ts` position:
  `engine:compact-simulate/internal/<path>:<line>:<col>` is that line and column of
  `packages/simulator/src/<path>`.
- A source that needs more than erasure (an enum, a namespace with values, a parameter
  property) fails the run before any spec, exit 2: `compact-test: cannot serve the
  built-in @openzeppelin/compact-simulator: cannot strip <path>: ...`.
- Specs cannot import `compact-simulate/internal/*`, by name or `engine:` URL, nor
  `vi.mock` it. See [`compact-test`](../compact-test/README.md#limits).

## Version

- `VERSION` is the `version` of `packages/simulator/package.json`, `0.6.0`. A test
  pins the two together.
- The sources are this checkout's `packages/simulator/src`. They can be ahead of the npm
  release that carries the same version number.

## An installed package

`compact-test` serves the built-in first. The `[test] simulator` key of `compact.toml`
decides:

| `[test] simulator` | An installed copy Node would find from the importing module | Specs get |
|---|---|---|
| absent | yes | the built-in, and one stderr line per run naming the installed copy and its version |
| absent | no | the built-in |
| `"builtin"` | either | the built-in, with no notice |
| `"installed"` | yes | the installed copy |
| `"installed"` | no | `Cannot find package '@openzeppelin/compact-simulator'` |

The notice, with an installed 0.5.0:

```text
compact-test: specs get the built-in @openzeppelin/compact-simulator 0.6.0; the installed 0.5.0 at /path/to/project/node_modules/@openzeppelin/compact-simulator is not loaded (set [test] simulator = "installed" to load it)
```

- It goes to stderr, once per run. stdout, the JSON report and the exit code are the
  same with and without it.
- It also prints when the two versions are equal (see [version](#version)). An
  unreadable `package.json` shows `unknown`. The version is shown with ASCII graphic
  characters only, cut at 32 characters; a version with none left shows `unknown`.
- Set the key, to either value, to silence it. `--write-types` never prints it.
- It is tied to use: it prints when the built-in first serves the package name to a
  project module, and names the copy found walking up from that module's directory, so
  a copy installed below the root is found too. A run where no module imports the
  package name prints none: this repository's `packages/simulator` specs import `src` by
  path, so a run there prints none.
- `"installed"` registers no simulator module: the package resolves from `node_modules`
  as any package does, and the built-in is never a fallback.
- Any other string exits 2: `[test] simulator must be "builtin" or "installed", not
  "<value>"`.

## Types

`tsc` needs declarations for `@openzeppelin/compact-simulator` when the package is not
installed. Write them into the project:

```sh
compact-test --write-types types/compact-simulator
```

Then point `paths` at them in `tsconfig.json`:

```json
{
  "compilerOptions": {
    "paths": {
      "@openzeppelin/compact-simulator": ["./types/compact-simulator/index.ts"]
    }
  }
}
```

- The set: `index.ts`, checked, and the 24 sources under `src/`, unchecked. `index.ts`
  starts with `// Written by compact-test. Do not edit.`, each source with
  `// @ts-nocheck` and then that line.
- `index.ts` imports a type from `@midnightntwrk/compact-runtime-v1`. With no runtime
  installed, `tsc` fails on it with `TS2307`; runtime types never turn into `any`.
- Checked with `moduleResolution` `nodenext` and `bundler`.
- Costs: a tsconfig that emits also emits the simulator files, and a `rootDir` that
  leaves the directory out fails with `TS6059`.
- The command reads no `compact.toml`, runs no spec, and exits 0. The path is relative
  to the current directory; a leading `..` resolves against the real one, and a `..`
  after a directory name (`nope/..`) is refused with exit 2. `--help` and `--version`
  beside it win; any other argument beside it exits 2.
- The directory must be absent, empty, or hold only files carrying the header. Those are
  replaced and the ones no longer in the set removed, with the directories that leaves
  empty, so a second run writes the same bytes.
- Any other file, a symlink (the target itself too, spelled `link`, `link/` or
  `link/.`), or a directory where a file of the set goes stops the write before
  anything changes: exit 2 with `compact-test: cannot write types into <dir>: <path>
  was not written by compact-test` (or `is a symlink`).
- Run it again after upgrading `compact-test`.

## Live exports

- `createLiveContext`, `registerLiveBackend` and the other live exports are carried as
  the package has them, so the export list is the package's.
- `MIDNIGHT_BACKEND=live` selects the live backend as in the package: `create` needs a
  registered backend or a `{ live }` option, else it throws.
- A dry import loads no midnight-js package. `createLiveContext` imports
  `@midnightntwrk/midnight-js-contracts` when called; that path is not checked on the
  engine.
- Planned: a live backend on the Rust chain stack ([`compact-wallet`](../compact-wallet),
  [`compact-deploy`](../compact-deploy)). Nothing here submits a transaction.

## Limits and differences

- For an error the simulator throws, the default reporter prints the built-in's frames
  (`engine:compact-simulate/internal/...`, positions in `packages/simulator/src`) down
  to the first frame in a project file, at most 5. vitest prints every frame.
- The simulator's imports of `@midnightntwrk/compact-runtime-v1` resolve from the test
  root. A spec whose own import of the runtime finds another copy, in a `node_modules`
  nested under the root, gets a second runtime instance beside the simulator's.
- A spec that imports the simulator's sources by file path, as the package's own specs
  do, loads them from disk, not from the built-in.
- The runner's [differences from vitest](../compact-test/README.md#differences-from-vitest)
  apply.

## Rust API

For a host other than `compact-test`: register `builtins()` with the engine, the entry
included.

| Item | What |
|---|---|
| `SPECIFIER` | `@openzeppelin/compact-simulator` |
| `INTERNAL_PREFIX` | `compact-simulate/internal/`, the prefix of the per-file modules |
| `VERSION` | The embedded package's version |
| `sources()` | The embedded `.ts` files: path under `src` and text |
| `builtins()` | The entry, then one stripped module per source. `Error::Strip` names the first source that fails |
| `write_types(dir)` | The types set. `Error::Refused` names the target and the offending path, `Error::Write` the path the OS failed on |

```rust,no_run
use compact_engine::{EngineError, RuntimeBuilder};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // A project with @midnightntwrk/compact-runtime-v1 installed.
    let project = std::env::current_dir()?;
    let builtins = compact_simulate::builtins()?;
    compact_engine::run(move |builder: RuntimeBuilder| {
        let mut builder = builder.project_root(project);
        for builtin in builtins {
            builder = builder.builtin_module(builtin.specifier.clone(), builtin.source.as_str());
        }
        let mut runtime = builder.build()?;
        runtime.run_main_code(
            "main",
            "import { createSimulator } from '@openzeppelin/compact-simulator';
             console.log(typeof createSimulator);",
        )?;
        Ok::<_, EngineError>(())
    })??;
    Ok(())
}
```

The doc test compiles this block; it needs a runtime install to run.

## Depends on

| Crate | For |
|---|---|
| [`compact-engine`](../compact-engine) | `strip_types` |

## Used by

[`compact-test`](../compact-test): it serves `builtins()` to every spec file and writes
the types with `--write-types`.

## Tests

```sh
npm ci --ignore-scripts --no-audit --no-fund --prefix crates/compact-simulate/tests/fixtures/package-specs
cargo test -p compact-simulate
```

- From the repo root. CI runs the same install before `cargo test --workspace`.
- The guard, `tests/package_specs.rs`, copies the package's `test/` and `src/` into a
  temp tree with the committed artifacts, links `node_modules` to the fixture install,
  and runs every spec through `compact-test` with `src` served by the built-ins. Every
  test must pass: a new skip in the package's specs fails it too. Unix only.
- Without the fixture install the guard fails, naming the `npm ci` command. It never
  skips.
- It also checks: a source copy where every file throws still passes (nothing loads
  from disk); a built-in whose body throws fails the run; a one-line change to
  `core/ContractSimulator.ts` fails the 2 tests vitest fails; every built-in links;
  the entry exports what `src/index.ts` exports.
- The fixture installs `@midnightntwrk/compact-runtime-v1` at the package's pin, and no
  midnight-js package. A test holds each.

The committed artifacts in `tests/fixtures/artifacts` are the package's sample contracts
compiled with compactc 0.38.0. `tests/fixtures/sample-contracts.sha256` holds each
sample contract's SHA-256. When a sample contract changes,
`committed_artifacts_match_the_sample_contracts` fails; it compares the hashes only.
Regenerate both from the repo root:

```sh
cargo run -p compact-build --bin compact-compiler -- +0.38.0 --src packages/simulator/test/fixtures/sample-contracts --out crates/compact-simulate/tests/fixtures/artifacts --skip-zk
(cd packages/simulator/test/fixtures/sample-contracts && sha256sum *.compact) > crates/compact-simulate/tests/fixtures/sample-contracts.sha256
```

## Exit test

CI runs the guard: the package's specs all pass on the built-in, the two throwing
controls hold, and one behaviour change fails the tests vitest fails. Measured locally,
with the titles that carry random values (`SampleZOwnable`, `ZOwnablePK`) normalised:

- The package's 20 spec files, 225 tests, unedited, run under `compact-test` with `src`
  served by the built-in. Per file and per test, names and statuses equal vitest
  5.1.1's on the TypeScript sources.
- Three one-line behaviour changes, applied to the built-in only, fail the same tests
  they fail under vitest on the changed `src`: 8, 2 and 6.
- compact-contracts at `a33034cc`, its 103 unit spec files, unedited, with the npm
  0.5.0 simulator installed and shadowed: 98 files match vitest 5.0.1 per test. The 5
  privacy specs fail to load: `node:diagnostics_channel.tracingChannel is not
  available`. With `simulator = "installed"`, the same 98 match.
