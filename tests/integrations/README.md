# compact-tools — integration tests

End-to-end tests for `@openzeppelin/compact-deployer` and the live backend of `@openzeppelin/compact-simulator` against a real local Midnight stack (proof-server + indexer + node, Docker).

## Layout

```
tests/integrations/
  local-env.yml             # Docker compose: proof-server + indexer + node
  vitest.config.ts          # Vitest config (one forked worker, long timeouts)
  tsconfig.json             # Type-check config; run by the root `yarn types`
  package.json              # Marks the tree as ESM; not a workspace member
  compact.toml              # Deployer config; paths resolve to this dir
  pattern-no-record.compact.toml  # Pattern-only config for patternNoRecord.spec.ts
  _harness/                 # Shared setup: walletPool, network, paths, …
  fixtures/
    Counter.compact         # Minimal one-circuit fixture
    PrivateCounter.compact  # Witness + private-state fixture
    Mint.compact            # One circuit that mints a shielded token
    KeyPair.compact         # One circuit that computes a Jubjub point
    signingkeys/            # Per-contract CMA keys (test-only)
    initstates/             # init_private_state JSON seeds
    witnesses/              # TS witness modules (resolved at deploy time)
    artifacts/              # Output of compact-compiler (gitignored)
  specs/
    deploy/                 # deploy, dry-run, history rotation/isolation,
                            #   proof-server auto, async-dispose, PrivateCounter,
                            #   pattern + no record, witnesses type guard
    wallet/                 # wallet pool, lifecycle, keystore+passphrase
    simulator/              # live circuit call, shielded mint, Jubjub point
    errors/                 # config-error surface
```

All orchestration (env-up / env-down / compile / test-integration) lives in
the top-level `/Makefile`; this directory holds only the test sources,
fixtures, and config.

This is **not** a workspace package. Its `package.json` only marks the tree
as ESM. Everything it imports (`@openzeppelin/compact-deployer`,
`@openzeppelin/compact-simulator`,
`@midnightntwrk/testkit-js`, `vitest`, `pino`) is declared in the root
`package.json` dev deps, and the root `test:integration` script invokes vitest
pointed at this folder. The root `yarn types` type-checks these sources via
`tests/integrations/tsconfig.json`.

## Run

From the repo root (`compact-tools/`):

```bash
make test-integration                                     # env-up → compile → test → env-down
```

Fixtures are compiled with `compact compile +0.38.0`. The deployer pins
compact-runtime-v1 0.23.0, and an artifact from an older compactc fails
when it loads with a `Version mismatch`. See "Supported stack" in
[`packages/deployer/README.md`](../../packages/deployer/README.md).

`make test-integration` is fully self-contained: it builds the packages
(the specs import them from `dist/`), brings the docker stack up, compiles
the fixture contracts, runs the specs, and tears the stack down at the
end. Teardown is wired via a `trap … EXIT` inside the Makefile recipe
so it fires once, whether the tests pass, fail, or you `Ctrl+C` out.

`yarn test:integration` is kept as a thin wrapper around the same
Make target so the CI invocation surface stays consistent with the
other yarn scripts.

### Iterative dev (skip the up/down cycle)

For fast inner-loop work (editing a spec and re-running) the up/down
dance is wasted time. Bring the stack up once, then call vitest
directly:

```bash
make build                                                # the specs import the packages from dist/
make env-up                                               # one-time
make compile                                              # idempotent; no-op if sources unchanged
yarn vitest run --config tests/integrations/vitest.config.ts
make env-down                                             # when you're done iterating
```

## What's covered

- **dry-run** — loads + validates the config without submitting a tx.
- **deploy** — deploys Counter to the local stack; asserts the exact `DeployResult` shape and the exact `status: "confirmed"` record persisted at `deployments/compact/local.json`.
- **history rotation** — redeploying rotates the previous head into `local.history.json`.
- **proof_server auto** — `proof_server = "auto"` boots a `DynamicProofServerContainer` from the `proof-server.yml` packaged in `@openzeppelin/compact-deployer`, deploys through it, and leaves none running afterwards. Needs Docker.
- **async-dispose cleanup** — a failure mid-prepare, after the proof server has started, unwinds the `AsyncDisposableStack`, leaving no container running. Needs Docker, same as above.
- **wallet lifecycle** — `Deployer.prepare` doesn't call `wallet.stop()` on dispose when `walletProvider` is injected (caller-owned).
- **history isolation** — Counter and SecondaryCounter share an artifact but maintain independent head/history slots per contract name.
- **keystore + passphrase** — `[wallet].keystore` configured in `compact.toml` resolves the seed via the `promptPassphrase` callback; wrong/missing passphrase fails with `WalletError`.
- **PrivateCounter** — exercises the `init_private_state` and `witnesses = { module, export }` resolution paths end-to-end.
- **pattern, in-code state, no ledger** — deploys `Fragmented` by name through the `"Fragment*"` pattern in `pattern-no-record.compact.toml`, with in-code `initialPrivateState` and `witnesses` and `record: false`. Asserts no deployments file, the four-transaction split, byte-equal verifier keys, and the stored private state.
- **simulator, live circuit call** — `createLiveContext` calls `applyDelta` on a deployed `PrivateCounter` through midnight-js: proved, submitted, and read back as the new `publicSum`.
- **simulator, live mint** — a circuit that mints a shielded token to the caller; the wallet's balance of the token goes from none to the minted amount.
- **simulator, live Jubjub point** — a circuit that computes a Jubjub point and takes none, which proof server 9.0.1 cannot prove. Runs on the stack's server and on the one `proof_server = "auto"` boots.
- **wallet pool** — every alias gets a synced wallet; all but `DAVE` hold dust.
- **witnesses option types** — `specs/deploy/witnesses.type-test.ts` is compiled by `yarn types` and never run. It checks that an interface-typed witness set passes the `witnesses` option as is.

## Notes

- Specs inject their wallet through `walletProvider`, taken from the shared pool in `_harness/walletPool.ts` (`TEST_MNEMONIC` plus hex seeds `0x…0001`–`0x…0004`). The node's genesis funds all but `0x…0004` (`DAVE`), so a spec that submits a transaction needs another alias. `[networks.local].wallet = { source = "local", index = 0 }` in `compact.toml` is there for a manual `compact-deploy --config tests/integrations/compact.toml` run; no spec goes through it.
- Pool wallets are built with `skipWalletCache`, since `make env-down` wipes the chain and a stale `.states/` snapshot would restore UTXOs that no longer exist.
- The CMA signing keys in `fixtures/signingkeys/*.signingkey` are fixed test values. Never use them for real deploys.
- The `deployments/` directory is wiped between test runs to keep specs hermetic. It, `fixtures/artifacts/`, and `logs/` are covered by the repo-root `.gitignore`.
