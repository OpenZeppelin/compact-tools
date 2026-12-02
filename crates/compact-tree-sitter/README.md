# compact-tree-sitter

Full [tree-sitter](https://tree-sitter.github.io) grammar for the Compact
smart-contract language (Midnight), with Rust bindings. `compact-lint`,
`compact-mock` and `compact-analyzer` parse through it.

## Provenance

- Vendored from [`tree-sitter-compact`](https://github.com/1NickPappas/compact-tree-sitter)
  0.3.0, commit `db96bab42e122bd72d9294192d7026d96c37cfc8`, Apache-2.0.
- `grammar.js`, `tree-sitter.json`, `queries/` and `src/` are upstream's, byte for byte.
- `test/corpus/` is upstream's tree-sitter corpus.
- Ours: `bindings/rust/`, `tests/`.
- `test/fixtures/upstream/`: the Compact formatter's examples (see its `NOTICE`).
- License and attribution: `LICENSE`, `NOTICE`.

## Rust API

- `LANGUAGE`, `NODE_TYPES`, `HIGHLIGHTS_QUERY`.
- `kinds`: node-kind and field-name constants (`kinds::CIRCUIT` is `cdefn`),
  plus `kinds::name_field(kind)`, the field holding a declaration's name.
- `kinds::is_doc_comment_text`: the grammar has one `comment` node for every
  comment. A doc comment is a `comment` whose text opens with `/**` and is
  longer than `/**/`.

Known upstream defects:

- A block comment ends only at a `*/` preceded by an odd run of `*` after the
  opener. Where the first `*/` follows an even run (`**/`, `/***/`, an odd-length
  banner such as `/*****/`), the comment runs on to a later closer, swallowing the
  code between, or is an `ERROR` without one. compactc ends it at the first `*/`.
  `/** a ***/` and `/****/` parse.
- A cast to a generic type, `x as Amount<64>`, parses as `(x as Amount) < 64`
  and the `>` is an `ERROR`. compactc accepts it.

## Regenerating

`src/` is generated and committed. Regenerate only with the CLI upstream used;
other versions produce a different parser (0.25.8 turns a `/* … */` inside a
body into `ERROR`).

```sh
npx -y tree-sitter-cli@0.26.13 generate
```

CI regenerates and fails on any diff under `crates/compact-tree-sitter/src`.

## Supported versions

| Grammar | Compact language | Compact toolchain |
|---------|------------------|-------------------|
| 0.2.x   | 0.23.0 – 0.28.0  | 0.31.1 – 0.36.1   |

## Tests

```sh
# Upstream corpus, from this directory.
npx -y tree-sitter-cli@0.26.13 test

# Bindings, kinds, doc comments, and the fixture corpora.
cargo test -p compact-tree-sitter

# Add an external tree of .compact files.
COMPACT_CORPUS_DIR=/path/to/contracts cargo test -p compact-tree-sitter -- --nocapture corpus
```

`tests/corpus.rs` asserts that no fixture produces an `ERROR` or `MISSING` node.
