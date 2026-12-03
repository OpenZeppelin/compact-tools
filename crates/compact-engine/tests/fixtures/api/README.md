# API fixtures

Modules the `tests/api.rs` tests load, with the project root set to this directory.

| File | Used for |
|---|---|
| `exports.mjs` | `call` on sync, async, throwing, rejecting and never-settling exports |
| `imports-missing.mjs` | a static import of a file that does not exist |
| `data.json` | JSON imported with and without `with { type: 'json' }` |
| `add.wasm` | a wasm module exporting `add(i32, i32)`, imported as an ES module |
| `bad.wasm` | bytes that are not wasm |
| `requires.cjs` | a `require` of any specifier, for the module hook tests; its `require` for the seal walk |
