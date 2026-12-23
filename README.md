[![Generic badge](https://img.shields.io/badge/Compact%20Compiler-0.36.0-1abc9c.svg)](https://docs.midnight.network/relnotes/compact/)
[![Contributor Covenant](https://img.shields.io/badge/Contributor%20Covenant-2.1-4baaaa.svg)](CODE_OF_CONDUCT.md)
[![OpenSSF Scorecard](https://api.securityscorecards.dev/projects/github.com/OpenZeppelin/compact-tools/badge)](https://api.securityscorecards.dev/projects/github.com/OpenZeppelin/compact-tools)

This project extends the Midnight Network with additional developer tooling.

# OpenZeppelin Compact Tools

> [!WARNING]
> **Internal tooling. Not audited.**
>
> These packages are built and maintained for the OpenZeppelin team's own
> Midnight development. They have not been audited, may contain bugs, and
> their APIs can change between releases without notice. Use them at your own
> risk. See [SECURITY.md](./SECURITY.md) for the full disclaimer and for how
> to report a vulnerability.

Tools for compiling, building, testing, and deploying Compact smart contracts. This is a monorepo containing:

- [`packages/builder`](./packages/builder) — programmatic library that drives the Compact compiler + builder
- [`packages/cli`](./packages/cli) — thin bin wrapper around the builder and deployer libraries (`compact-compiler`, `compact-builder`, `compact-deploy`)
- [`packages/deployer`](./packages/deployer) — deployer library that submits a compiled contract to a Midnight network. Pins one Midnight stack: see [Supported stack](./packages/deployer/README.md#supported-stack)
- [`packages/launcher`](./packages/launcher) — shared launcher the linter, the profiler and the mocker use to download, verify and cache their prebuilt Rust binaries
- [`packages/linter`](./packages/linter) — bin wrapper around the [`compact-lint`](./crates/compact-lint) crate, the doc-comment linter for Compact sources
- [`packages/mocker`](./packages/mocker) — bin wrapper around the [`compact-mock`](./crates/compact-mock) crate, the mock contract generator for Compact modules
- [`packages/profiler`](./packages/profiler) — runner library and bin wrapper around the [`compact-profile`](./crates/compact-profile) crate, the capacity profiler for contract transactions
- [`packages/simulator`](./packages/simulator) — TypeScript simulator to run and test Compact contracts locally
- [`crates/compact-build`](./crates/compact-build) — Rust port of the `compact-compiler` and `compact-builder` bins, installed from a checkout with `cargo install`
- [`crates/compact-toolchain`](./crates/compact-toolchain) — compiler-spawning code shared by the Rust crates, not published
- [`crates/compact-engine`](./crates/compact-engine) — embedded V8 that runs compiled contracts, their runtime and TypeScript with no Node process, not published
- [`crates/compact-test`](./crates/compact-test) — test runner for TypeScript spec files written against vitest's API, on `compact-engine`, installed from a checkout with `cargo install`
- [`crates/compact-simulate`](./crates/compact-simulate) — `@openzeppelin/compact-simulator` built into `compact-test`, so specs need no simulator package installed, not published
- [`crates/compact-lsp`](./crates/compact-lsp) — language server for Compact sources, with `compact-lint` diagnostics and fixes. Built from source only
- [`crates/compact-analyzer`](./crates/compact-analyzer) — analysis library behind `compact-lsp`: compiler diagnostics, formatter, tree-sitter queries

See each package's README for usage, options, and examples.

## Installation

Pick the package that matches what you need:

```bash
# Programmatic library — call the compiler/builder from TypeScript
yarn add --dev @openzeppelin/compact-builder

# CLI bins (compact-compiler, compact-builder) for use in package.json scripts
yarn add --dev @openzeppelin/compact-cli

# Simulator — test Compact contracts locally
yarn add --dev @openzeppelin/compact-simulator

# Linter — check doc comments in .compact sources
yarn add --dev @openzeppelin/compact-linter

# Profiler — count the contract calls that fit in a transaction and a block
yarn add --dev @openzeppelin/compact-profiler

# Mocker — generate test mocks for Compact modules
yarn add --dev @openzeppelin/compact-mocker

# Deployer — deploy a compiled contract from TypeScript
yarn add --dev @openzeppelin/compact-deployer
```

`compact-cli` depends transitively on `compact-builder` and
`compact-deployer`, so installing the CLI gives you both the binaries and the
underlying libraries.

```bash
yarn compact-compiler --help
yarn compact-builder --help
yarn compact-deploy --help
```

```ts
import { CompactCompiler, CompactBuilder } from '@openzeppelin/compact-builder';
import { createSimulator } from '@openzeppelin/compact-simulator';
```

## Requirements

- Node.js >= 22 for `packages/builder` and `packages/simulator`, >= 24 for `packages/cli`, `packages/deployer`, `packages/launcher`, `packages/linter`, `packages/mocker` and `packages/profiler`
- Yarn 4 (Berry)
- Turbo
- Optional: Midnight Compact toolchain installed and available in `PATH`

Confirm your Compact toolchain:

```bash
$ compact compile --version

Compactc version: 0.29.0
0.29.0
```

## Development

Clone the repo and install dependencies at the root:

```bash
nvm install
yarn
```

Build everything:

```bash
yarn build
```

Run tests (root runs package tests via Turbo):

```bash
yarn test
```

Rust crates: `cargo test --workspace` needs the `compact-engine` and `compact-simulate`
fixture installs first, as CI does. From the root:

```bash
for pin in pin-0.23 pin-0.21 pin-0.19 pin-0.16; do
  npm ci --ignore-scripts --prefix crates/compact-engine/tests/fixtures/$pin
done
npm ci --ignore-scripts --no-audit --no-fund --prefix crates/compact-simulate/tests/fixtures/package-specs
cargo test --workspace
```

See [`crates/compact-engine`](./crates/compact-engine/README.md#tests) and
[`crates/compact-simulate`](./crates/compact-simulate/README.md#tests).

Format and lint (Biome):

```bash
yarn lint
yarn lint:fix
```

Clean generated artifacts:

```bash
yarn clean
```

## Contributing

Before opening a PR, please read `CODE_OF_CONDUCT.md`. Use the root scripts to build, test, and format. For targeted work inside a package, run the scripts in that package directory.

## License

MIT, except `crates/compact-tree-sitter` (Apache-2.0) and `crates/compact-analyzer` and
`crates/compact-lsp` (`MIT AND Apache-2.0`). Each of those crates ships its license texts.
