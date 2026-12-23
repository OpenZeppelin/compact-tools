# compact-engine test fixtures

## Exit test (`tests/exit.rs`)

One contract, `Counter.compact`, compiled by four compilers and run on the runtime each
one targets. `driver.mjs` runs the same steps on every pin and prints one JSON line per
step; the engine's output must equal Node's `node.out` byte for byte.

| Case | Compiler | Runtime | Expected |
|---|---|---|---|
| `pin-0.23/` | 0.38.0 | `@midnightntwrk/compact-runtime-v1` 0.23.0 | `node.out` |
| `pin-0.21/` | 0.36.0 | `@midnight-ntwrk/compact-runtime` 0.21.0 | `node.out` |
| `pin-0.19/` | 0.34.0 | 0.19.0 | `node.out` |
| `pin-0.16/` | 0.31.0 | 0.16.0 | `node.out` |
| `pin-0.16/mismatch/` | 0.36.0 | 0.16.0 | the runtime's version-mismatch error |

| File | Role |
|---|---|
| `count-random.mjs` | imported first by each `main.mjs`; counts `crypto.getRandomValues` calls |
| `driver.mjs` | the steps; absorbs the three `createCircuitContext` shapes |
| `<pin>/contract/` | the compiler's `index.js` and `index.js.map`, unmodified (`index.d.ts` is left out) |
| `pin-0.23/fails-assert.mjs`, `pin-0.21/fails-assert.mjs` | leaves the failed assert uncaught, for the source-map frames |
| `pin-0.21/example.ts` | the crate README's TypeScript driver, verbatim; run by `tests/example.rs` |
| `pin-0.21/example.out` | Node's output of `example.ts` |

Output rules: no absolute paths or `file://` URLs, no clock or entropy values, and every
`Intl` call names `en-US` and `timeZone: 'UTC'`.

### Compile

`sourceRoot` in each map is the path from `contract/` back to the compiler's working
directory, so compile from this directory into a direct child of it. Compiled with
`compact` 0.5.1:

```sh
cd crates/compact-engine/tests/fixtures
for pair in 0.38.0:pin-0.23 0.36.0:pin-0.21 0.34.0:pin-0.19 0.31.0:pin-0.16; do
  version=${pair%%:*}
  compact compile +$version --skip-zk Counter.compact out-$version
  cp out-$version/contract/index.js out-$version/contract/index.js.map ${pair#*:}/contract/
done
cp out-0.36.0/contract/index.js pin-0.16/mismatch/contract/
rm -r out-0.38.0 out-0.36.0 out-0.34.0 out-0.31.0
```

### Install

`cargo test` needs each pin installed; a missing install fails the test with this
command. From the repo root:

```sh
for pin in pin-0.23 pin-0.21 pin-0.19 pin-0.16; do
  npm ci --ignore-scripts --prefix crates/compact-engine/tests/fixtures/$pin
done
```

### Bless

`node.out` must come from Node, never from the engine. Recorded with Node 24.15.0, from
the repo root:

```sh
for pin in pin-0.23 pin-0.21 pin-0.19 pin-0.16 pin-0.16/mismatch; do
  node crates/compact-engine/tests/fixtures/$pin/main.mjs > crates/compact-engine/tests/fixtures/$pin/node.out
done
node crates/compact-engine/tests/fixtures/pin-0.21/example.ts > crates/compact-engine/tests/fixtures/pin-0.21/example.out
```

The contract frames in the source-map exit tests come from
`node [--enable-source-maps] crates/compact-engine/tests/fixtures/<pin>/fails-assert.mjs`.
The runtime's own frame stays `dist/error.js:41:15` in both tests: the engine never
applies a map under `node_modules`, while Node with `--enable-source-maps` maps it to
`src/error.ts`.

## Other fixtures

Each directory's README lists its cases and, where Node or vitest is the reference, its
bless command: [`api/`](api/README.md), [`cjs/`](cjs/README.md),
[`conditions/`](conditions/README.md), [`node-host/`](node-host/README.md),
[`parity/`](parity/README.md), [`source-maps/`](source-maps/README.md),
[`typescript/`](typescript/README.md).
