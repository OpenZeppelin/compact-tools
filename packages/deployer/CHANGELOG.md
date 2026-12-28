# Changelog

All notable changes to `@openzeppelin/compact-deployer` are documented in this
file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this package adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

## 0.6.0 (2026-12-28)

### Changed

- **Breaking:** Artifacts are compiled with `compact compile +0.38.0`, without `--feature-ledger-10`. `Artifact.load` throws `ConfigError` for an artifact of another runtime or ledger, also when the old runtime package is still installed (#268)
- **Breaking:** Recompiling from 0.36 rotates some verifier keys, among them those of circuits that mint, serialize or deserialize. A 0.38 circuit fails on, or misreads, a value a 0.36 circuit serialized, so a contract that stores such values needs a migration or a redeploy, not only a key update (#268)
- **Breaking:** Finish a `partial` split deploy with 0.5.3 before you upgrade. This version refuses its 0.36 artifacts, and refuses the resume with recompiled ones if a key already on chain changed. `--force` then abandons that contract (#268)
- **Breaking:** The Midnight packages move to the `@midnightntwrk` scope, no hyphen. `DeployerOptions` takes the wallet and private-state providers of the new packages (#268)
  - `@midnight-ntwrk/compact-runtime` is now `@midnightntwrk/compact-runtime-v1` `0.23.0`
  - `@midnightntwrk/midnight-js-*` and `@midnightntwrk/testkit-js` `7.0.0-rc.1`
  - `@midnightntwrk/compact-js` `6.2.0-rc.0`
- **Breaking:** A proof server URL that redirects is refused, so `proof_server` must name the final address. A 429 answer is now retried (#268)
- **Breaking:** Contracts compiled with 0.38.0 need proof server `9.0.2` or newer, which `proof_server = "auto"` now boots. `9.0.1` answers `/prove` with a 500 for a circuit that computes a Jubjub point and takes none (#268)
- The one-copy pins are `@midnightntwrk/ledger-v9` `1.0.2` and `@midnightntwrk/onchain-runtime-v4` `4.0.2`. Drop the `@midnight-ntwrk/platform-js` one (#268)

## 0.5.3 (2026-12-10)

### Fixed

- `Artifact.load` accepts a contract with no proven circuits, which compactc builds without `keys/` or `zkir/`. It reads `compiler/contract-info.json` to tell such a contract from an artifact with missing keys (#265)

## 0.5.2 (2026-11-20)

### Changed

- midnight-js moves to `5.0.1` with:
  - `@midnight-ntwrk/compact-js` `3.0.2`
  - `@midnightntwrk/ledger-v9` `1.0.2`
  - `@midnight-ntwrk/testkit-js` `5.0.1`
  - `@midnightntwrk/wallet-sdk-facade` `5.0.1`, with the other wallet SDK packages at the versions `@midnightntwrk/wallet-sdk` `2.0.1` pins
  The one-copy pins move to `@midnightntwrk/ledger-v9` `1.0.2` and `@midnightntwrk/onchain-runtime-v4` `4.0.2`. midnight-js `5.0.0` builds calls the node refuses: `Custom error: 104` ("ran out of gas budget") for a call that stores a shielded coin without growing state, and `Custom error: 231` for a call that takes an unshielded deposit (#236)

## 0.5.1 (2026-11-19)

### Changed

- `pino` moves to `^10.3.1` and `smol-toml` to `^1.7.1` (#231)

## 0.5.0 (2026-11-16)

### Changed (breaking)

- midnight-js moves to `5.0.0` with:
  - `@midnight-ntwrk/compact-js` `3.0.0`
  - `@midnightntwrk/ledger-v9` `1.0.0`
  - `@midnight-ntwrk/testkit-js` `5.0.0`
  - `@midnightntwrk/wallet-sdk-facade` `5.0.0`, with the other wallet SDK packages at the versions `@midnightntwrk/wallet-sdk` `2.0.0` pins
  Minimums from midnight-js: proof server `9.0.0`, indexer `4.4.0-rc.6`, and a node newer than `2.1.0-rc.4`, which refuses every call it builds. Verified stack, the one `proof-server.yml` and the integration suite pin: proof server `9.0.1`, node `2.1.101`, indexer `4.4.101`. Pin `@midnightntwrk/ledger-v9`, `@midnightntwrk/onchain-runtime-v4` and `@midnight-ntwrk/platform-js` to one copy each (#220)
- `Artifact.load` throws `ArtifactNotFoundError` for an artifact without `compiler/contract-manifest.json`, which compactc 0.36.0 writes and midnight-js checks every key and circuit against; without the check, the first key read failed with midnight-js's `ZkArtifactIntegrityError` naming provider options the deployer does not expose (#220)

### Changed

- `DeployerOptions.privateStateProvider` takes the midnight-js 5.0.0 provider, which reads and writes a contract's states through `forContract(address)`. Signing keys stay on the provider (#220)

### Fixed

- `proof_server = "auto"` boots `midnightntwrk/proof-server:9.0.1`. The `9.0.0-rc.6` it booted cannot prove circuits compiled with compactc 0.36.0: deploys succeed, and the first circuit call fails at `/check` with `unrecognised discriminant` (#215)

## 0.4.0 (2026-11-05)

### Changed

- **Breaking:** `@midnight-ntwrk/compact-runtime` moves to `0.21.0`. Compile artifacts with `compact compile +0.36.0`. Generated code checks the runtime version at load, so an older artifact throws `Version mismatch` when it loads. Every verifier key changes with the recompile, so a maintenance update of a contract deployed from 0.34 artifacts rotates all of its keys (#208)

## 0.3.1 (2026-09-25)

### Fixed

- A fragmented deploy of a contract compiled with `--feature-zkir-v3` no longer fails its verifier-key insert with `expected header tag 'midnight:verifier-key[v6]:'`. Each key is inserted under the version the ledger accepts for it (#200)

## 0.3.0 (2026-09-24)

### Added

- `[contracts]` pattern keys, so one entry covers many contracts: a name pattern (`"Mock*"`) or a directory pattern (`"**/test/mocks/*"`) matched under the new `[profile].src_dir`. `{name}` expands to the contract name and `artifact` defaults to it. See the README's "Patterns" section (#193)
- `initialPrivateState` on `DeployerOptions` and `RunDeployOptions` sets the initial private state in code and overrides `[contracts.X].init_private_state`. A `private_state_id` with no initial private state from either source fails with exit 2, and so does an in-code state with no `private_state_id` (#193)
- `witnesses` on `DeployerOptions` and `RunDeployOptions` sets the witness implementations in code and overrides `[contracts.X].witnesses` (#193)
- `record` on `DeployerOptions` and `RunDeployOptions`, default `true`. With `false` a deploy reads and writes no deployments ledger, so it never resumes and `deploymentsFile` is `''` (#193)
- With no fragment budget, a later deploy of the same artifact on the same network starts at the size an earlier halving in the process settled on, instead of every circuit (#193)

### Changed

- **Breaking:** the deploy stack moves to Ledger v9. Compile artifacts with `compact compile +0.34.0`; an older one fails at submit with `Version mismatch`. Versions in the README's "Supported stack" (#192)
- **Breaking:** signing and verifying keys are tagged `{ tag, value }`, not hex. `SigningKey.ledgerKey` gives that form and `ChainSnapshot.committee` is `SignatureVerifyingKey[]`. `signing_key_file` on disk is unchanged (#192)
- yarn and pnpm need one resolution, `@midnightntwrk/ledger-v9`, down from six (#192)
- `proof_server = "auto"` boots `midnightntwrk/proof-server:9.0.0-rc.6` (#192)
- `@midnightntwrk/ledger-v9` moves from 1.0.0-rc.3 to 1.0.0-rc.5. npm now needs the pin too, as `overrides`. Update the yarn / pnpm resolution to match (#193)
- **Breaking:** `CompactConfigData.contracts` holds partial entries, which `CompactConfig.contract(name)` merges and validates. `listContracts()` returns exact keys only; `listPatterns()` returns the pattern keys (#193)

## 0.2.0 (2026-09-15)

### Added

- Fragmented deploy for contracts too large for one block, driven by `--circuits-per-tx` / `[contracts.X].circuits_per_tx`, with resume from chain state and a strict verify before `confirmed`. See the README's "Large contracts" section (#174)
- `DeployResult` gains `fragments` and `circuits`; both appear in `--json`, alongside a failed fragmented deploy's `address`, `circuitsOnChain`, `circuitsPending`, and `txId` (#174)
- Exit codes `7` (`BlockLimitError`: the deploy tx was refused as too large at the configured or minimum fragment size) and `8` (`FragmentDeployError`: fragmented deploy incomplete and resumable) (#174)

### Changed

- `DeploymentRecord` gains a `partial` member. A single-tx deploy still writes only `pending` then `confirmed`, so an exhaustive `switch` on `status` needs a new arm only if it reads records from a split deploy (#174)
- A deploy that fits one transaction is unchanged: same transaction, same `pending` then `confirmed` records, no chain read and no maintenance transaction (#174)

## 0.1.0 (2026-09-09)

### Fixed

- `@midnight-ntwrk/ledger-v8` is pinned to 8.1.0, the exact version `midnight-js-protocol` 4.1.1 requires, so an npm install of the package holds one ledger copy. With 8.1.2 a second copy was nested and every deploy failed with `expected instance of DustParameters`. yarn and pnpm users add the resolutions listed in the README's "Supported stack" section (#171)

### Added

- Initial package. `Deployer` and `runDeploy` build and submit a Compact deploy transaction from a `compact.toml` profile, resolving the artifact, constructor args, initial private state, and contract signing key, then record the result in `<deployments_dir>/<network>.json` (#86)
- Wallet support: seed-file / `MN_DEPLOYER_SEED` / keystore / prefunded-local seed resolution, a per-seed on-disk sync cache under `.states/`, and a `proof_server = "auto"` mode that boots a testkit-js proof-server container for the run (#86)
- Supported deploy stack is `@midnight-ntwrk/compact-runtime` 0.16.0 and `@midnight-ntwrk/ledger-v8` 8.1.0; artifacts must be compiled with `compact compile +0.31.1`. See the README's "Supported stack" section (#86)
- A packaged `proof-server.yml`, pinning `midnightntwrk/proof-server:8.0.3`, is what `proof_server = "auto"` boots. `auto` no longer depends on a compose file in the working directory, though one there still wins (#165)
