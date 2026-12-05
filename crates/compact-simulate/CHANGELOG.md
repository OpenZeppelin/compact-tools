# Changelog

All notable changes to `compact-simulate` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this crate adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

### Added

- `@openzeppelin/compact-simulator` built into `compact-test`: the package's TypeScript sources, one built-in module per file, types stripped in place (#259)
- `builtins()`, `sources()`, `SPECIFIER`, `INTERNAL_PREFIX` and `VERSION` for a host that serves the module (#259)
- `write_types`: the types set behind `compact-test --write-types` (#259)
- Drift guard: the package's own specs run on the built-in modules in CI, on committed contract artifacts (#259)
