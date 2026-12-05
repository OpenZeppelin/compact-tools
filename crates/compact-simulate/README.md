# compact-simulate

Planned: nothing is implemented yet. Built in phase 4 (Dry simulator), with its live
backend in phase 7 (Live backend), of the Rust tooling migration.

The Compact simulator as a module built into [`compact-test`](../compact-test). It keeps
the `@openzeppelin/compact-simulator` API that specs import today, so spec files,
simulators and witnesses stay unchanged. It replaces
[`packages/simulator`](../../packages/simulator): the dry half in phase 4, the rest in
phase 7.

## Provides

| Part | Phase | Target |
|---|---|---|
| Built-in module | 4 | `createSimulator`, `defineSimulator` and the dry backend |
| Types file | 4 | Hand-written TypeScript declarations for the module |
| `createLiveContext` | 7 | The live backend, built in |

- The API is the TypeScript package's. See its [README](../../packages/simulator/README.md)
  and [exports](../../packages/simulator/src/index.ts).
- Which of the package's other exports the module carries is not designed yet.
- The module is JavaScript glue embedded in the binary. It runs on
  [`compact-engine`](../compact-engine) over the project's installed
  `@midnight-ntwrk/compact-runtime`, which matches the project's compiler pin.

## Depends on

| Crate | For |
|---|---|
| [`compact-engine`](../compact-engine) | Running the compiled contract and the runtime |
| [`compact-test`](../compact-test) | The binary that hosts the module |
| The phase 6 chain stack: [`compact-wallet`](../compact-wallet), [`compact-deploy`](../compact-deploy) | The live backend's wallet, sync, proving and submit, phase 7 |

## Known constraints

- Measured on a prototype runner: the TypeScript simulator 0.5.0, loaded from
  `node_modules`, runs 92 of the 97 compact-contracts unit spec files with the same
  per-test results as vitest. The 4 that fail to load are open in the
  [`compact-test`](../compact-test/README.md#open) README.
- Between phases 4 and 7 the TypeScript simulator and this module both exist. They must
  behave the same.
- The embedded sources are `packages/simulator/src` of this checkout, so they can be
  ahead of the npm release that shares their version (`VERSION`, from its
  `package.json`).
- The live harness stays on Node and vitest until phase 7.
- The live backend submits transactions. On the deploy prototype a circuit call on a
  compactc 0.36.0 artifact is proved, then rejected; see
  [`compact-deploy`](../compact-deploy). That rejection blocks phase 7.
- No Rust indexer client exists. Deploys need none.

## Open

- The live backend's wallet and private-state store: depends on the scope of
  [`compact-wallet`](../compact-wallet).
- An indexer client, only if the live backend needs indexer queries.
- The root cause of the rejected 0.36.0 circuit call.

## Exit test

- Phase 4: the simulator package's own tests pass on the built-in module. Then the 97
  compact-contracts unit spec files pass unchanged. The 4 that import the live-harness
  stack depend on how [`compact-test`](../compact-test) handles them.
- Phase 7: the compact-contracts live suite passes.
