# Node host fixtures

Scripts the `tests/node_host.rs` tests run, with the project root set to this directory.
Each prints one JSON line per behaviour; the engine's output must equal Node's byte for
byte. Rows where the engine differs from Node on purpose (absent web globals,
`process.env`, `process.exit`, inert builtins, `os.tmpdir`, the platform and arch, a
fired timer's `refresh`, the `fs` options the shim refuses) are Rust tests instead.

| File | Rows |
|---|---|
| `globals.mjs`, `globals.out` | engine built-ins, encoding and `TextDecoder` streaming, `atob`/`btoa`, `DOMException`, `crypto`, `Buffer`, `URL`, `structuredClone`, `performance`, `process`, timer handles, task order |
| `builtins.mjs`, `builtins.out` | `node:fs`, `path`, `url`, `crypto`, `os`, `util`, `buffer`, `tty`, `async_hooks`, `events`, the builtins that share an object (`process`, `console`, `timers`, `path/posix`, `util/types`, `sys`), one module object per builtin, and a sloppy callback's `caller` |
| `requires-builtins.cjs` | `require` of builtins, bare and with `node:` |
| `files/` | what the `fs` rows read: a text file, invalid UTF-8, a symlink and a directory |

Output rules: no absolute paths or `file://` URLs, no clock or entropy values, no
platform or arch values, and every `Intl` call names `en-US` and `timeZone: 'UTC'`.

## Bless

The `.out` files must come from Node, never from the engine. Recorded with Node 24.15.0,
from the repo root:

```sh
for name in globals builtins; do
  node crates/compact-engine/tests/fixtures/node-host/$name.mjs > crates/compact-engine/tests/fixtures/node-host/$name.out
done
```
