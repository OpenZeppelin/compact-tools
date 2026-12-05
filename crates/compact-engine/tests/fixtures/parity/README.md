# Resolver and CommonJS parity fixture

A project whose packages are hand-written and committed under `node_modules/`. The root
`.gitignore` un-ignores them for this directory only. `tests/parity.rs` runs `main.mjs`
and compares its output with `node.out`, then checks each error code with a static import.

| Path | Used for |
|---|---|
| `main.mjs`, `node.out` | one JSON line per resolver, format and CommonJS behaviour |
| `package.json` | `type: module` and the `#` imports |
| `lib/`, `cjsdir/`, `cjs/`, `real-pkg/`, `data.json`, `add.wasm` | the files the rows import |
| `node_modules/dep`, `node_modules/user` | a nested package wins over a hoisted one |
| `node_modules/@scope/pkg` | a scoped package with subpath exports |
| `node_modules/fallback`, `order-*`, `patterns`, `sugar` | `exports` arrays, condition order, pattern keys, conditions without `.` keys |
| `node_modules/legacy` | `main` without an extension |
| `node_modules/link-pkg` | a symlink to `real-pkg`: one module instance |
| `node_modules/utf8bad` | ES module, CommonJS, JSON and TypeScript sources with an invalid UTF-8 byte |
| `node_modules/escape`, `badjson`, `looped` | the error rows: targets leaving the package, invalid `package.json`, a symlink loop |

## Bless

`node.out` must come from Node, never from the engine. Recorded with Node 24.15.0, from
the repo root:

```sh
node crates/compact-engine/tests/fixtures/parity/main.mjs > crates/compact-engine/tests/fixtures/parity/node.out
```

Node prints an experimental warning for the wasm import on stderr; it is not part of
`node.out`.
