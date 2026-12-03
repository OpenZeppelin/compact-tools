# Node host fixtures

Scripts the `tests/node_host.rs` tests run, with the project root set to this directory.
Each prints one JSON line per behaviour; the engine's output must equal Node's byte for
byte. Rows where the engine differs from Node on purpose (absent web globals,
`process.env`, `process.exit`) are Rust tests instead.

| File | Rows |
|---|---|
| `globals.mjs`, `globals.out` | engine built-ins, encoding, `atob`/`btoa`, `DOMException`, `crypto`, `Buffer`, `URL`, `structuredClone`, `performance`, `process`, task order |

Output rules: no absolute paths or `file://` URLs, no clock or entropy values, and every
`Intl` call names `en-US` and `timeZone: 'UTC'`.

## Bless

The `.out` files must come from Node, never from the engine. Recorded with Node 24.15.0,
from the repo root:

```sh
node crates/compact-engine/tests/fixtures/node-host/globals.mjs > crates/compact-engine/tests/fixtures/node-host/globals.out
```
