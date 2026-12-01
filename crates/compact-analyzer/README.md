# compact-analyzer

Analysis library behind [`compact-lsp`](../compact-lsp). Internal to this workspace
(`publish = false`).

Forked from 1NickPappas/compact-lsp v0.6.1 (fd13558), MIT.

| Module | Holds |
|---|---|
| `diagnostics` | `DiagnosticEngine`: finds `compactc.bin`, runs it with `--vscode --skip-zk`, parses its errors into LSP diagnostics, reports the toolchain versions |
| `formatter` | `FormatterEngine`: finds `format-compact` and formats a buffer through it |
| `parser` | `ParserEngine`: tree-sitter queries for symbols, folding, hover, definitions, references, completion, signature help, imports, semantic tokens and syntax errors |
| `version` | `LanguageVersion`: the parsed `MAJOR.MINOR.PATCH` the registry gates on |

- Parses through the workspace grammar, [`compact-tree-sitter`](../compact-tree-sitter).
- Compiler and formatter lookup order: see
  [`compact-lsp`](../compact-lsp/README.md#compiler-and-formatter-discovery).
- Tests: see [`compact-lsp`](../compact-lsp/README.md#testing).

## License

MIT, copyright 1NickPappas ([`LICENSE`](LICENSE)). `src/lib.rs`, `src/diagnostics.rs`,
`src/version.rs` and `src/formatter.rs` carry `Copyright (C) 2025 Midnight Foundation`
and `SPDX-License-Identifier: Apache-2.0` headers ([`LICENSE-APACHE`](LICENSE-APACHE)).
