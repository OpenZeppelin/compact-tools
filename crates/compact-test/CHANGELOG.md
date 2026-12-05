# Changelog

All notable changes to `compact-test` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this crate adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

### Added

- `compact-test` binary: runs TypeScript spec files written against vitest's API in `compact-engine`, one runtime per file, with no Node process (#259)
- Built-in `vitest` module: `describe`, `it`, `test`, the four hooks, `.skip`, `.only`, `.todo`, `skipIf`, `runIf`, `each`, and timeouts (#259)
- `expect` with 22 matchers, `.not`, `.resolves`, `.rejects` and `expect.any`, each recorded case checked against vitest 5.1.1 (#259)
- `vi.fn`, `vi.spyOn`, `vi.hoisted`, `vi.clearAllMocks`, `vi.restoreAllMocks` and `vi.mock` of a bare package specifier with a factory (#259)
- `[test]` table in `compact.toml`: `include`, `exclude`, `test_timeout`, `hook_timeout`, `simulator` and `[test.env]` (#259)
- Built-in `@openzeppelin/compact-simulator` from `compact-simulate`, with a stderr notice when it shadows an installed copy (#259)
- `--write-types <DIR>`: writes the built-in simulator's types for `tsc` (#259)
- Uncaught exceptions and unhandled rejections fail their file; a file that never yields is stopped (#259)
- Files run in parallel, `--jobs` at a time (#259)
- `--json` report with vitest's field names plus the unhandled errors (#259)
