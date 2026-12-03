# CommonJS fixtures

CommonJS files the `tests/cjs.rs` tests import, with the project root set to this
directory. The expected values match Node 24.

| File | Used for |
|---|---|
| `shared.cjs`, `requires-shared.cjs` | `import` and `require` share one `module.exports` |
| `cycle-a.cjs`, `cycle-b.cjs` | a `require` cycle sees partial exports |
| `data.json`, `json-twice.cjs` | `require` of JSON, with and without the extension |
| `reexport.cjs`, `chain.cjs`, `leaf.cjs` | named exports through `module.exports = require(..)` and a spread |
| `loop-a.cjs`, `loop-b.cjs` | a re-export cycle |
| `requires-dual.cjs`, `dual-*` | the `require` condition in `package.json` `imports` |
| `esm.mjs`, `requires-esm.cjs` | `require` of an ES module |
| `throws.cjs`, `shebang.cjs` | frame positions, with and without a shebang |
| `throws-at-load.cjs` | a body that throws while it loads |
| `throws-once.cjs`, `requires-twice.cjs` | a body that threw runs again on the next `require` |
| `addon.node` | `require` of a native addon, which the engine refuses |
| `imports-later.cjs` | `import()`, `__filename` and `__dirname` inside a CommonJS file |
