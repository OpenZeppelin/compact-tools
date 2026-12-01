# Changelog

All notable changes to `compact-build` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this crate adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

### Added

- `compact-compiler` and `compact-builder` binaries, a Rust port of the `@openzeppelin/compact-cli` bins and the `@openzeppelin/compact-builder` library, with the same flags, artifact layout and `dist/` steps (#259)
- `compact-compiler` runs the `[mock]` build of `compact-mock` in process; `COMPACT_MOCK_BINARY` still spawns a binary instead (#259)
- `COMPACT_BUILD_COMPACT_BIN` names the `compact` executable (#259)
- Exit code 2 for usage, config, IO and toolchain errors; 1 stays for a failed compile, mock compile or `tsc` run (#259)
- `--help`, `-h` and `--version` print locally and run nothing (#259)
- Arguments the bins do not consume reach `compact compile` verbatim, and files compile in sorted order (#259)
- A hierarchical `.compact` copy that would leave `dist/` fails the build (#259)
