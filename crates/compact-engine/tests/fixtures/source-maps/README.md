# Source map fixtures

Modules the `tests/source_maps.rs` tests load, with the project root set to this
directory. Each `gen.js` throws on line 2, column 9; its map sends that position to line
10, column 5 of `Gen.compact`. The expected frames follow the engine's rules, so there is
no Node reference to bless.

| Case | Map | Expected top frame |
|---|---|---|
| `with/` | external, `Gen.compact` present | `with/Gen.compact:10:5` when enabled, `with/gen.js:2:9` when off |
| `without/` | external, `Gen.compact` missing | `without/gen.js:2:9` |
| `node_modules/mapped/` | external, `Gen.compact` present | `node_modules/mapped/gen.js:2:9` |
| `inline/` | `data:` URL naming `../with/Gen.compact` | `with/Gen.compact:10:5`, even when off |

`Gen.compact` is not Compact source: only its line count matters. Each `package.json`
sets `"type": "module"`, so every `gen.js` loads as an ES module.
