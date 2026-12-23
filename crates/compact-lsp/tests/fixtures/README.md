# Test fixtures

Real, compiler-validated Compact projects used by the end-to-end suites.
Unlike the inline raw strings in `ccc_integration.rs`, these are written to
disk so the LSP, `compactc`, and `format-compact` all operate on the same
files.

All fixtures are written in the language subset accepted by every supported
toolchain (0.31.1 to 0.38.0, language 0.23.0 to 0.30.0) unless a manifest
marks them as version-gated.

## Layout

| Directory | Purpose |
|---|---|
| `portable/` | Compiles cleanly on every supported toolchain. Exercises modules, plain/prefix/selective imports, enums, structs, ledgers, witnesses, generics, and deliberately messy formatting. |
| `crossfile/` | Cross-contract calls (`ref.transfer(...)`). Requires language 0.26.0 (toolchain 0.34.0); does not compile on 0.31.1. |
| `broken/` | One file per error class (parse error, type error, unbound identifier, bad import). Every file must fail to compile. |
| `unicode/` | Valid source with non-ASCII comments/text before symbols, for position-encoding tests. |
| `toolchain/` | Symbols and rules that change between language versions, for gating tests. |
| `lint/` | compact-lint cases for the server's lint layer and code actions. See below. |

## `lint/`

Each case directory has its own `compact.toml`. A test copies the case into a temporary
directory (`common::copy_lint_case`), so a rewrite never touches the fixture.

| Case | Holds |
|---|---|
| `undocumented/` | An undocumented ledger behind non-ASCII text, a forbidden `@return`, `[lint.fix] placeholder`; `excluded/` (listed in `exclude`) and `Mock.fragment.compact`, both never linted |
| `no-lint-table/` | A `compact.toml` with the deployer's tables only: lint is off |
| `malformed/` | A `[lint]` table that does not load: one warning, lint is off |
| `overrun/` | A block comment whose first `*/` follows `**`, published as `parse` |

Declarations carry a `lint` prefix (`lintTotal`, `lintDouble`): the workspace scan indexes
these files, so a name shared with another fixture would collide.

## Verified behaviour (toolchain → language)

| Fixture | 0.31.1 (0.23.0) | 0.34.0 (0.26.0) | 0.35.0 (0.27.0) | 0.36.0 (0.28.0) | 0.36.1 (0.28.0) | 0.37.0 (0.29.0) | 0.38.0 (0.30.0) |
|---|---|---|---|---|---|---|---|
| `portable/token.compact` | ok | ok | ok | ok | ok | ok | ok |
| `portable/lib.compact` | ok | ok | ok | ok | ok | ok | ok |
| `portable/imports_plain.compact` | ok | ok | ok | ok | ok | ok | ok |
| `portable/imports_prefix.compact` | ok | ok | ok | ok | ok | ok | ok |
| `portable/imports_selective.compact` | ok | ok | ok | ok | ok | ok | ok |
| `portable/messy.compact` | ok | ok | ok | ok | ok | ok | ok |
| `unicode/comments.compact` | ok | ok | ok | ok | ok | ok | ok |
| `crossfile/token.compact` | error | ok | ok | ok | ok | ok | ok |
| `crossfile/caller.compact` | error | ok | ok | ok | ok | ok | ok |
| `broken/parse_error.compact` | error | error | error | error | error | error | error |
| `broken/type_error.compact` | error | error | error | error | error | error | error |
| `broken/unbound_id.compact` | error | error | error | error | error | error | error |
| `broken/bad_import.compact` | error | error | error | error | error | error | error |
| `toolchain/newer_symbols.compact` | error (unbound `sha512`) | error (unbound `sha512`) | ok | ok | ok | ok | ok |
| `toolchain/contract_pure_circuit.compact` | not run | ok | ok | error (`cannot declare circuit`) | error (`cannot declare circuit`) | error (`cannot declare circuit`) | error (`cannot declare circuit`) |
| `toolchain/numbered_set.compact` | error (unbound `NumberedSet`) | error (unbound `NumberedSet`) | error (unbound `NumberedSet`) | error (unbound `NumberedSet`) | error (unbound `NumberedSet`) | error (unbound `NumberedSet`) | ok |

`sha512` is added in language 0.26.103, so neither 0.26.0 (0.34.0) nor
0.23.0 (0.31.1) has it. `DiagnosticEngine` passes `--feature-zkir-v3` iff
the compiler's `--help` lists it, which 0.34.0 and 0.35.0 need for `sha512`.

Language 0.23.0 has no contract types, so `contract_pure_circuit.compact`
sets `applies_from = "0.26.0"` and is left out of the manifest there.

Language facts learned while calibrating (keep fixtures in this subset):

- A relative `import "./file"` only works when the imported file contains
  exactly one `module` definition; top-level-only files are rejected with
  `does not contain a (single) module defintion`.
- `new type X = Y` is nominal (returning it as `Y` is a type error); plain
  `type X = Y` is a transparent alias.
- `Counter.increment`/`decrement` take `Uint<16>`; `Map.lookup` and ledger
  writes require `disclose` on circuit parameters.
- A type-parameterized circuit cannot be exported at the top level; export it
  from a module instead.
- `Uint<8> + Uint<8>` widens to `Uint<0..511>`, so declare a wider return type.
- No fixture needs a `pragma language_version` line; the compiler infers it.

## Calibration

`crates/compact-lsp/tests/compiler_fixtures.rs` compiles every fixture with
the detected compiler and asserts the manifest in `expected.toml`. When the
fixtures change, re-run the compiler by hand and update the manifest:

```bash
~/.compact/versions/<ver>/<target>/compactc.bin --vscode --skip-zk <file> <outdir>
```

The tests skip when no compiler is detected unless
`COMPACT_LSP_REQUIRE_COMPILER=1`. `COMPACT_LSP_EXPECT_COMPILER=<version>`
fails the run unless the detected compiler's `--version` starts with
`<version>`.
