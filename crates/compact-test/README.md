# compact-test

Planned: nothing is implemented yet. Built in phase 3 (Test runner) of the Rust tooling
migration.

A test runner binary that executes users' TypeScript spec files in
[`compact-engine`](../compact-engine). It replaces `vitest` for contract unit specs.
Spec files, simulators and witnesses stay in TypeScript, unchanged. It replaces no
package of this repository.

## Provides

The `compact-test` binary. Its CLI and output are not designed yet. The target
configuration is a `[test]` table in `compact.toml`, in place of `vitest.config.ts`. Its
keys are not designed yet.

The test API covers what contract specs use, and no more:

| Area | Scope |
|---|---|
| Suites and tests | `describe`, `it`, `.each`, `.skip`, `.only`, `.todo`, `skipIf`, `runIf`, a timeout argument |
| Hooks | `beforeAll`, `beforeEach`, `afterEach`, `afterAll` |
| `expect` | The matchers below, `.not`, `.rejects`, `.resolves`, `expect.any` |
| Node | The `node:*` subset of [`compact-engine`](../compact-engine) |
| Imports | `vitest` as a specifier, package `imports` aliases such as `#test-utils/*`, `.js` specifiers that name `.ts` files |
| Not covered | `vi.*` (`vi.mock` included), fake timers, snapshots, `expect.extend`, `expect.soft`, `expect.assertions`, watch mode, coverage, editor integration |

Matchers, the 16 the compact-contracts unit suite uses: `toBe`, `toStrictEqual`,
`toThrow`, `toEqual`, `toBeInstanceOf`, `toHaveLength`, `toThrowError`, `toMatch`,
`toBeDefined`, `toBeGreaterThan`, `toBeLessThan`, `toContain`, `toBeLessThanOrEqual`,
`toBeUndefined`, `toBeGreaterThanOrEqual`, `toMatchObject`.

Used by [`compact-sim`](../compact-sim), which is built into this binary.

## Known constraints

Measured on a prototype, against the compact-contracts unit suite under vitest 5.0.1
(97 spec files, 2,951 tests):

| Result | Files | Tests |
|---|---|---|
| Same names and statuses as vitest, per test | 92 | 2,770 |
| Same statuses, different names: `Math.random()` values in `it.each` titles | 1 | 56 |
| Fail to load | 4 | 125 |

- The 4 privacy specs fail at import. Shared helpers import the live-harness network
  stack (`testkit-js`, pino, axios, `@apollo/client`, ws) at module top level. That stack
  needs `worker_threads`, `diagnostics_channel` and streams. The dry tests never call it.
- `fast-check` and `ethers` load from `node_modules`. `ethers` needs inert stand-ins for
  `net`, `zlib` and `http`.
- One spec file: 0.57 to 0.61 s, cold start included. vitest: 0.95 to 1.05 s warm, 4.6 s
  cold.
- The prototype runs one file at a time. On the whole suite that is slower than vitest's
  parallel workers.
- Async failure locations land one line early. Sync ones are exact.
- Two `expect` implementations pass the same 92 files: a hand-written one, and vitest's
  own loaded from `node_modules`. An all-pass suite cannot show that a matcher is too
  lenient.

## Open

- `expect`: hand-written in the binary, or vitest's own from the project's `node_modules`.
- vitest's own `expect` as a CI cross-check, fed with flipped expectations.
- The 4 specs that import the live-harness stack: a lazy import in compact-contracts, a
  larger Node-compat layer, or staying on vitest.
- Parallel file execution, one isolate per worker.
- Comparing test names that carry random values.

## Exit test

The [simulator package's](../../packages/simulator) own TypeScript tests pass under
`compact-test`, still on the TypeScript simulator.
