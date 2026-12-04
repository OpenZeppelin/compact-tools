# compact-wallet

Planned: nothing is implemented yet. Listed for phase 6 (Chain stack) of the Rust tooling
migration. Its scope is open.

Wallet-side state for the Rust chain tools: the parts the upstream Midnight node toolkit
does not provide. It would replace the keystore, seed and private-state parts of
[`packages/deployer`](../../packages/deployer). Whether it stays a separate crate or folds
into [`compact-deploy`](../compact-deploy) is undecided.

## Already upstream

`midnight-node-toolkit` and `midnight-node-ledger-helpers`: Rust, Apache-2.0, unpublished
git dependencies.

| Need | Supplied by |
|---|---|
| Seeds, BIP39 mnemonics | `midnight-node-ledger-helpers` |
| Wallet sync | `midnight-node-toolkit`: replays every block from genesis over node RPC |
| DUST balance, fee balancing | `midnight-node-toolkit` |
| Proving, submit | `midnight-node-toolkit`: remote proof server or local prover |

## Candidate scope

Missing upstream:

| Need | TypeScript reference |
|---|---|
| Keystore: passphrase-encrypted seed | [Keystore format](../../packages/deployer/README.md#keystore-format) |
| Seed files | [Wallet seed resolution](../../packages/deployer/README.md#wallet-seed-resolution) |
| Private-state store | The deployer's LevelDB store, see [Wallet cache](../../packages/deployer/README.md#wallet-cache) |

## Used by

| Crate | Phase | Needs |
|---|---|---|
| [`compact-deploy`](../compact-deploy) | 6 | Seed, keystore, private-state store for a deploy |
| [`compact-simulate`](../compact-simulate), live backend | 7 | A wallet that submits transactions, and a private-state store |

## Known constraints

- One toolkit build serves one node release. The pin is set in
  [`compact-deploy`](../compact-deploy).
- Sync replays from genesis: under 1 s for 350 blocks on a local node. Unmeasured on a
  long chain.
- The TypeScript deployer syncs from the indexer and caches wallet state on disk. The
  toolkit needs no indexer.
- On the local dev preset, seed `0x…04` holds no DUST and cannot pay fees. Seeds 1 to 3
  can.

## Open

- Separate crate, or part of [`compact-deploy`](../compact-deploy).
- Sync caching on a long chain. The toolkit has optional fetch and ledger-state caches,
  untried.
- Its API: not designed yet.

## Exit test

Shared with [`compact-deploy`](../compact-deploy): the deployer integration scenarios
pass on a local node.
