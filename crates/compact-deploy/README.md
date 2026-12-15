# compact-deploy

Planned: nothing is implemented yet. Built in phase 6 (Chain stack) of the Rust tooling
migration.

The `compact-deploy` binary in Rust, on `midnight-node-toolkit` as a library. It replaces
[`packages/deployer`](../../packages/deployer) and the `compact-deploy` bin of
[`packages/cli`](../../packages/cli).

## Kept unchanged

| Surface | Reference |
|---|---|
| CLI | [deployer README: CLI](../../packages/deployer/README.md#cli) |
| `compact.toml` schema | [Sample config](../../packages/deployer/README.md#sample-config), [Patterns](../../packages/deployer/README.md#patterns) |
| Deployment records | [CLI](../../packages/deployer/README.md#cli), [Resuming](../../packages/deployer/README.md#resuming) |

The TypeScript deployer syncs through the indexer. How its indexer-specific options map
onto a sync without one is not designed yet. A Rust library API is not designed yet.

## Pipeline

| Step | Supplied by |
|---|---|
| Seed, keys | `midnight-node-ledger-helpers` |
| Keystore, seed files, private-state store | Not upstream: [`compact-wallet`](../compact-wallet) or this crate |
| Wallet sync, DUST balance, fees | Toolkit: block replay over node RPC |
| Constructor or circuit into a ledger intent | No Rust implementation: [`compact-engine`](../compact-engine) runs the compiled contract |
| Intent into a balanced, proved, submitted transaction | Toolkit |
| Contract address, state readback | Toolkit, node RPC |
| Tx hash, block height, rejection reason | Toolkit logs them and returns none |
| Fragmented deploy (verifier-key inserts) | Toolkit: its built-in contract only |
| Deployment records, `compact.toml` | Ported from the TypeScript deployer |

## Known constraints

- Node RPC and a proof server suffice. No indexer.
- The toolkit is an unpublished git dependency: 54 packages from 7 git repositories.
  crates.io rejects git dependencies.
- One toolkit build serves one node release. Against another release it panics during
  replay (`StateRootMismatch`).
- `toolkit-2.1.101` pins the same ledger crates as this workspace. It still adds ledger 8
  next to ledger 9. A consumer copies its `[patch.crates-io]` table (2 entries) into the
  workspace root.
- `smoldot` (GPL-3.0-or-later with Classpath exception) enters the graph through `subxt`.
- Build needs: cmake, perl, a C compiler, pkg-config, OpenSSL headers.

Measured on a prototype crate of 147 lines. The deploy intent came from a Node script.
Everything after it ran in Rust.

| Measure | Value |
|---|---|
| compactc 0.36.0 contract, deploy to a local node 2.1.0-rc.4 | 15 to 17 s; 24.9 s through the TypeScript CLI |
| Same on `toolkit-2.1.101` and node 2.1.101 | 20.4 to 23.0 s |
| Cold release build | 14 min (2.1.0-rc.4); 16 min 35 s on a busy machine (2.1.101) |
| Release binary, unstripped | 148 MB (2.1.0-rc.4); 159 MB (2.1.101) |

## Open

- Shipping as a binary only (`publish = false`), pinned to a toolkit tag whose ledger
  crates match the workspace: `toolkit-2.1.101`.
- Licence review for `smoldot`.
- A circuit call on a compactc 0.36.0 artifact (intent built by midnight-js 5.0.1) is
  proved, then rejected: `ran out of gas budget`. Same on two node releases. Not
  root-caused. A call on a compactc 0.33 artifact, with an intent from toolkit-js,
  succeeds. This blocks phase 7.
- Sync time on a long chain. The toolkit replays every block from genesis: under 1 s for
  350 local blocks.
- Returning tx hash, block height and rejection reason: a small upstream patch, or a sender in
  this crate.
- Fragmented deploy for custom contracts.
- Supporting several node releases: several builds or feature-gated toolkit versions.

## Exit test

The deployer integration scenarios pass on a local node.
