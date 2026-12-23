# compact-lsp

Language server for Compact sources. It answers editor requests from a tree-sitter
parse of the open buffers, runs `compactc` for compiler diagnostics and
`format-compact` for formatting, and publishes [`compact-lint`](../compact-lint)
findings with their fixes. The analysis lives in
[`compact-analyzer`](../compact-analyzer); this crate holds the server and the
`compact-lsp` binary, which speaks LSP over stdio.

Forked from 1NickPappas/compact-lsp v0.6.1 (fd13558), MIT.

## Build

```sh
cargo build --release -p compact-lsp
# binary: target/release/compact-lsp
```

- From source only. See [Not in this release](#not-in-this-release).
- Logs go to stderr. `RUST_LOG` sets the filter, default `info`.

## Editor setup

`.compact` files must reach the server with the language id `compact`.

### VS Code

Through the generic LSP client extension `llllvvuu.llllvvuu-glspc`, in `settings.json`:

```jsonc
{
  "glspc.languageId": "compact",
  "glspc.serverCommand": "/path/to/compact-tools/target/release/compact-lsp",
  "glspc.serverCommandArguments": [],
  // Optional: pin the compiler instead of the active toolchain.
  "glspc.environmentVariables": {
    "COMPACT_COMPILER": "/home/<user>/.compact/versions/0.36.1/x86_64-unknown-linux-musl/compactc.bin"
  }
}
```

### Neovim

Neovim 0.11 or later:

```lua
vim.filetype.add({ extension = { compact = "compact" } })

vim.lsp.config("compact_lsp", {
  cmd = { "/path/to/compact-tools/target/release/compact-lsp" },
  filetypes = { "compact" },
  root_markers = { "compact.toml", ".git" },
  -- Optional: pin the compiler instead of the active toolchain.
  cmd_env = { COMPACT_COMPILER = "/path/to/compactc.bin" },
  -- Optional: lint is on by default.
  init_options = { lint = { enable = true } },
})
vim.lsp.enable("compact_lsp")
```

## Features

| Request | What the server answers |
|---|---|
| Diagnostics | Three layers, merged per document: `compact-syntax` (tree-sitter), `compactc` (compiler), `compact-lint` |
| Completion | Keywords, types, snippets, standard library, local, imported and workspace symbols. Triggers: `.` `:` `<` |
| Hover | Keywords, types, standard library and declared symbols |
| Go to definition | Same file, imports, workspace |
| Find references | Same file and across files |
| Rename | Workspace-wide, with prepare |
| Signature help | Triggers: `(` `,` |
| Document symbols, workspace symbols | Circuits, witnesses, ledgers, structs, enums, type aliases, modules, contract types, constructors |
| Folding ranges | Blocks, declarations, `if` / `for`, comments |
| Semantic tokens | Full document |
| Formatting | Whole document and range, through `format-compact` |
| Code actions | `compact-lint` quick fixes and fix-alls |

- Standard-library and built-in method entries are gated on the detected compiler's
  language version. With no compiler, every entry is shown.
- The workspace root is scanned for `.compact` files once, after `initialized`.

When each diagnostic layer is recomputed:

| Event | `compact-syntax` | `compact-lint` | `compactc` |
|---|---|---|---|
| open | yes | yes | yes |
| change | yes | yes | 500 ms after the last change |
| save | yes | yes | yes, plus every file that imports the saved one |
| close | cleared | cleared | cleared |

A keystroke keeps the previous `compactc` layer until the debounced pass replaces it.

A `compactc` error in an included or imported file is shown on the line that includes
it, prefixed with that file's name and position.

A debounced `compactc` run is killed when a newer pass supersedes it. Any `compactc` run
is killed after 120 s; the timeout is logged and leaves the `compactc` layer empty.

## compact-lint in the editor

Lint runs on open, change and save, over the unsaved buffer. A code-action request
recomputes the findings, and the fixes of only the diagnostics it sends.

### Config

- The server walks up from the document's directory to the first `compact.toml`, as
  `compact-lint check` does.
- The `[lint]` table, its `include` / `exclude` globs and `[lint.rules]` levels apply as
  in the CLI. `--strict` is never applied.
- A `compact.toml` change is picked up on the next run.

Lint is off for a document when:

- no `compact.toml` is found above it;
- the `compact.toml` has no `[lint]` table (logged once per file version);
- the `[lint]` table does not load (one `window/showMessage` warning per file version);
- the selection does not include it. The default `include` also skips `*.fragment.compact`
  and files under `<[mock].test_dir>/artifacts`;
- its path below the `compact.toml` directory passes through a symlink, which the CLI walk
  does not follow;
- its URI is not `file://`;
- the client sent `initializationOptions.lint.enable: false`.

`initializationOptions.lint.enable` is a boolean, default `true`, read once at
`initialize`.

### Diagnostics

| LSP field | Value |
|---|---|
| `source` | `compact-lint` |
| `code` | the rule id, such as `missing-doc` |
| `severity` | `error` → Error, `warn` → Warning, `info` → Information. `off` is not published |
| `message` | the message, then a newline and the advice when there is one |
| `range` | the finding's span, in UTF-16 columns |
| `data` | `{ "rule": "<id>", "version": <document version> }` |

- A `parse` finding on an `ERROR` or `MISSING` node is left to `compact-syntax`.
- A block comment whose first `*/` follows an even run of `*` is published as
  `compact-lint` with code `parse`, at that closer. The syntax layer has no message for
  it (see [Known limitations](#known-limitations)).

### Code actions

| Kind | Title | Applies |
|---|---|---|
| `quickfix` | the fix's title, such as `Safe fix: Rename @return to @returns` | one finding's fix. Preferred when it writes no placeholder |
| `source.fixAll.compact-lint` | `Fix all safe compact-lint problems` | every fix that writes no placeholder |
| `source.compact-lint.fixAllWithPlaceholders` | `Fix all compact-lint problems, inserting placeholders` | what `compact-lint fix` writes, `[lint.fix] placeholder` included |

- A quick fix is offered for each `compact-lint` diagnostic the client sends back in the
  request that matches a fixable finding by code, range and message.
- `only: ["source"]` or `["source.fixAll"]` returns the safe fix-all alone, so a
  fix-on-save setting never writes placeholders. The placeholder fix-all needs
  `only: ["source.compact-lint"]`, its own kind, or no `only`.
- A fix-all whose edits would change the file's declarations is not offered.

### Left out of the editor

- `format`: the server formats through `format-compact`.
- `mock-coverage`: plans the whole `[mock]` table, not one file.
- `constraints-unmeasured`, `constraints-unmeasurable` and `fill-constraints`: they compile
  the contract.

## Supported toolchains

| Toolchain | Language | Runtime | `--ledger-version` | `--feature-zkir-v3` |
|---|---|---|---|---|
| 0.31.1 | 0.23.0 | 0.16.0 | `ledger-8.0.2` | not listed |
| 0.34.0 | 0.26.0 | 0.19.0 | `ledger-9.1.0.0-rc.3` | listed, passed |
| 0.35.0 | 0.27.0 | 0.20.0 | `ledger-9.1.0.0-rc.3` | listed, passed |
| 0.36.0 | 0.28.0 | 0.21.0 | `zkir-3.2.0-rc.2` | not listed, rejected |
| 0.36.1 | 0.28.0 | 0.21.0 | `zkir-3.2.1` | not listed, rejected |
| 0.37.0 | 0.29.0 | 0.22.0 | `zkir-3.2.1` | not listed, rejected |
| 0.38.0 | 0.30.0 | 0.23.0 | `zkir-3.2.1` | not listed, rejected |

- Values are each toolchain's own `--language-version`, `--runtime-version` and
  `--ledger-version` output.
- The server passes `--feature-zkir-v3` only when `compactc.bin --help` lists it.
- The startup log names the detected toolchain, such as
  `Compact compiler 0.36.1 (language 0.28.0, zkir 3.2.1, runtime 0.21.0)`.
- CI runs the compiler-backed suites on 0.31.1, 0.34.0, 0.35.0, 0.36.1, 0.37.0 and
  0.38.0.
- Completion and hover know the symbols up to language 0.28.0. `NumberedSet`,
  `Counter.raiseTo` and `Counter.lowerTo` (0.30.0) are missing.
- From language 0.30.0, `serialize` and `deserialize` take an event's listed size plus 2.

## Compiler and formatter discovery

Resolved once, when the server starts. Restart it after `compact update`.

| Order | Compiler | Formatter |
|---|---|---|
| 1 | `COMPACT_COMPILER` | `COMPACT_FORMATTER` |
| 2 | `$COMPACT_DIRECTORY/bin/compactc`, resolved to the `compactc.bin` beside its target | `$COMPACT_DIRECTORY/bin/format-compact`, resolved to its target |
| 3 | `~/compactc/compactc.bin` | `~/compactc/format-compact` |
| 4 | `compactc.bin`, then `compactc`, on `PATH` | `format-compact` on `PATH` |

- `COMPACT_DIRECTORY` defaults to `~/.compact`, so step 2 follows the active toolchain.
- An empty `COMPACT_COMPILER` / `COMPACT_FORMATTER`, or one naming a missing file, falls
  through to the next step without a warning.
- Point `COMPACT_COMPILER` at a toolchain's `compactc.bin`. The `$COMPACT_DIRECTORY/bin/compactc`
  symlink fails when run by that path.
- No compiler: no `compactc` layer and no language gating. No formatter: formatting
  requests fail with a message.

## Testing

```sh
# Everything; compiler- and formatter-backed tests self-skip when none is found.
cargo test -p compact-analyzer -p compact-lsp

# Lint, code actions and diagnostic layers only.
cargo test -p compact-lsp --test lint_diagnostics --test lint_code_actions --test diagnostic_layers
```

| Env var | Effect |
|---|---|
| `COMPACT_LSP_REQUIRE_COMPILER=1` | a test that needs `compactc` fails instead of skipping |
| `COMPACT_LSP_REQUIRE_FORMATTER=1` | a test that needs `format-compact` fails instead of skipping |
| `COMPACT_LSP_EXPECT_COMPILER=<version>` | fails unless the detected compiler's `--version` starts with `<version>` (`0.36.1` does not match `0.36.10`), and when no compiler is found |

`COMPACT_LSP_EXPECT_COMPILER` catches a wrong `COMPACT_COMPILER` path that silently falls
back to the active toolchain.

Without a compiler these self-skip, each printing a line that starts with `skipping`:

- `tests/compiler_diagnostics.rs`, `compiler_fixtures.rs`, `compiler_version_gating.rs`;
- `tests/compiler_edit_safety.rs`: rename cases need `compactc`, formatting cases need
  `format-compact`;
- the compiler cases in `tests/diagnostic_layers.rs`, `lint_diagnostics.rs` and
  `unicode_positions.rs`;
- the `compact-analyzer` probes in `src/diagnostics/tests.rs` and
  `src/diagnostics/probe_backfill.rs`.

One toolchain, with no silent skips:

```sh
v=0.36.1
T=$(echo ~/.compact/versions/$v/*)
COMPACT_COMPILER=$T/compactc.bin COMPACT_FORMATTER=$T/format-compact \
COMPACT_LSP_REQUIRE_COMPILER=1 COMPACT_LSP_REQUIRE_FORMATTER=1 COMPACT_LSP_EXPECT_COMPILER=$v \
  cargo test -p compact-analyzer -p compact-lsp --no-fail-fast -- --nocapture 2>&1 | tee lsp-$v.log
grep '^skipping' lsp-$v.log   # expect no output
```

The tests that expect no lint need no ancestor of the system temp directory to hold a
`compact.toml` with a `[lint]` table.

Fixture layout: [`tests/fixtures/README.md`](tests/fixtures/README.md).

## Known limitations

- A block comment whose first `*/` follows an even run of `*` after the opener (`**/`,
  `/***/`) runs on to a later `*/` in the vendored grammar, swallowing the code between,
  or is an `ERROR` without one. `compactc` ends it at the first `*/`. `compact-lint` and
  `compact-mock` report a parse error at that closer. `/** a ***/` and `/****/` parse.
- The grammar parses a cast to a generic type, `x as Amount<64>`, as `(x as Amount) < 64`.
  `compact-syntax` reports `unexpected '>'` there, and `compactc` accepts the file. Telling
  it from a real `<` typo needs type information the parser lacks, so the error stays.
- The grammar has no doc-comment node. A doc comment is a `comment` classified by its text
  in Rust.
- The standard-library registry records one signature per name per language range.
  Further overloads, such as `ecMul` on other curves or `neg` and `inv` per field type, are
  named only in the entry's doc text.
- The parser counts lines at `\n` only. Rename, prepare-rename and Find References refuse
  a document with a lone `\r` line ending, and range formatting returns no edits for it.
- A file whose syntax tree is deeper than 200 nodes gets no parser features: no symbols,
  completion, hover, semantic tokens or `compact-syntax` errors. That takes 49 nested
  parentheses, or a chain of 193 `+` or `.field` links. `compactc` diagnostics and lint
  still run.
- Hover, definition, signature help, references and rename skip a member access whose
  receiver holds more than 32 identifiers, accesses and calls, such as `x` followed by 32
  `.field` links.
- `compactc` diagnostics can sit at stale positions for up to 500 ms after an edit.
- Live compiler diagnostics write `.compact-lsp-temp-*.compact` beside the source while
  `compactc` runs. A concurrent `compact-lint check` walk can pick it up.
- Lint in the editor leaves out `format`, `mock-coverage`, constraint measuring and
  `fill-constraints`.

## Not in this release

- npm package or launcher.
- VS Code extension.
- Release workflow entry or prebuilt binaries.
- crates.io publish: `publish = false`, the crates.io name belongs to upstream.

## License

MIT, copyright 1NickPappas ([`LICENSE`](LICENSE)). These imported files carry
`Copyright (C) 2025 Midnight Foundation` and `SPDX-License-Identifier: Apache-2.0`
headers ([`LICENSE-APACHE`](LICENSE-APACHE)):

- `crates/compact-lsp/src/server/builtins.rs`
- `crates/compact-lsp/src/server/stdlib.rs`
- `crates/compact-analyzer/src/lib.rs`
- `crates/compact-analyzer/src/diagnostics.rs`
- `crates/compact-analyzer/src/version.rs`
- `crates/compact-analyzer/src/formatter.rs`

The grammar crate, [`compact-tree-sitter`](../compact-tree-sitter), is Apache-2.0 with its
own `NOTICE`.
