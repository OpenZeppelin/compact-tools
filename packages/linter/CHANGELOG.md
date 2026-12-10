# Changelog

All notable changes to `@openzeppelin/compact-linter` are documented in this
file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this package adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

### Added

- `check` reports `mock-coverage` (default `warn`) when `compact.toml` has a `[mock]` table: a module under its `src` with an exported circuit that no `[[mock.rules]]` glob matches and `[mock].exclude` does not list, a module a glob rule skips as generic, and an exported circuit that none of its generated mocks exposes. A fragment constructor covers the init circuit. A `[mock]` table that does not load is one finding on `compact.toml` (#247)
- `compact_lint::buffer` in the crate: findings and fixes for one unsaved buffer, through the same rules, fixes and file selection as `check` and `fix` (#260)
- A `cli` cargo feature, on by default, holds the binary, `fill-constraints`, `clap` and `portable-pty`, so a library consumer can build without them (#260)
- `constraints.source_root`: the directory `compact-builder` records a source relative to (its `--src`), from the `compact.toml` directory. It defaults to `src` beside `constraints.artifacts`; `--artifacts` does not move it (#237)

### Changed

- `constraints.sources` defaults to `{dir}/test/artifacts/Mock{stem}.compact` first, where `compact-mock` writes a generated mock, then the two `test/mocks` templates. With a `[mock]` table, a module's generated mocks are tried first, led by the one that passes the most circuits through with no injected call or guard, then by the fewest injected calls, and the first template follows `[mock].test_dir` (#247)
- The default `include` skips `*.fragment.compact` files and generated mocks under `[mock].test_dir` (#247)
- Sources parse with the full Compact grammar. A syntax error inside a circuit or constructor body is left to the compiler and does not stop the doc rules (#260)
- A block comment whose first `*/` follows an even run of `*` (`**/`, `/***/`, an odd-length banner such as `/*****/`) is reported as `parse` at that closer: the grammar does not end the comment there, where compactc does. `/** a ***/` and `/****/` parse (#260)
- A `parse` finding points at the start of the declaration enclosing the defect, not at the offending token (#260)
- `/**/` no longer swallows the code up to the next `*/` (#260)
- Identifiers with Unicode letters parse (#260)

### Fixed

- `check` previews the doc skeleton that `fix` writes for `missing-constraints` on an undocumented circuit, not a lone `@constraints` line (#260)
- A lone `\r` ends a doc comment line, so a tag after one is no longer read as part of the line above (#260)
- A rename, `@module` or `@constraints` fix on a row that a lone `\r` splits into two doc lines rewrites the tag it reported, not an earlier mention of it in prose (#260)
- `fix` no longer inserts or reorders tags in a doc comment holding a lone `\r`, where it doubled the ` * ` gutter and hid the existing tags. It still renames and rewrites values there (#260)
- `doc-placeholder` reports a tag that a lone `\r` puts on the `@constraints` row, which it skipped (#260)
- `fill-constraints` refuses sources whose file names match, ignoring case, since they share one `<artifacts>/<Contract>/` directory. Every mode checks it before compiling or reading anything, `--no-compile` included. One file under two spellings, such as a path with `..`, is one source (#237)
- **Breaking:** `fill-constraints --no-compile` takes a `circuit-info.json` only for the file its recorded `source` names, resolved from the `compact.toml` directory and from `constraints.source_root`. It refuses an empty or missing `source`, one that names another file, and one that names two existing files. To migrate, set `constraints.source_root` to the builder's `--src` directory, or compile the contract again (#237)

## 0.2.0 (2026-11-26)

### Added

- `check` reports a tag value, section body or untagged paragraph still equal to `fix.placeholder`, such as the `TODO` that `fix` writes, as `doc-placeholder`: a warning that `--strict` makes an error (#244)

### Changed

- The bin resolves `compact-lint` through the new `@openzeppelin/compact-launcher` dependency. Environment variables, cache paths and download URLs are unchanged (#239)
- The cached `compact-lint` binary is now verified against the package's `checksums.txt` on every run, and downloaded again when it does not match or is not a regular file. Without `COMPACT_LINT_BINARY`, a run with no `checksums.txt` in the package exits 2. A new cache directory gets mode `0700` (#239)
- A `fix.placeholder` that opens with a tag, such as `@todo`, is a config error (#244)
- `fix` puts a blank line under a tag it inserts above untagged prose, so the prose no longer becomes the tag's value (#244)

## 0.1.0 (2026-11-19)

### Added

- `compact-linter` bin, a launcher that downloads the [`compact-lint`](https://github.com/OpenZeppelin/compact-tools/tree/main/crates/compact-lint) release binary for the host, verifies its SHA-256, and runs it (#186)
- `check` reports doc-comment issues in Compact sources: a missing doc comment, a missing or forbidden tag, a `@module` name that differs from the module, and a missing or malformed `@constraints` annotation on an exported non-pure circuit (#182)
- `fix` writes the repairs `check` marks fixable: doc skeletons, missing tags and sections, tag renames, block order and `@constraints k=?, rows=?` placeholders. `--dry-run` previews them (#184)
- `fill-constraints` compiles each contract and writes every circuit's measured `k` and `rows` into its `@constraints` annotation and into `<artifacts>/<Contract>/circuit-info.json`, the file `compact-builder` writes (#185, #189)
- Config in the `[lint]` table of `compact.toml`, with a level per rule (`error`, `warn`, `info`, `off`) under `[lint.rules]` (#189)
- Section entries such as `@notice Privacy` in `kinds.<kind>.tags` and `sections`, with the `unknown-section` and `tag-order` rules (#189)
- `--reporter concise|github`, `--diagnostic-level`, `--error-on-warnings`, `--max-diagnostics`, `--colors` and `--timings` on every command (#189)
