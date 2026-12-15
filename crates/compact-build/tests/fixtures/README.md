# Test fixtures

## Stubs

`bin/` stands in for the toolchain. `tests/support` puts it first on `PATH` and sets
`COMPACT_BUILD_COMPACT_BIN` to `bin/compact`, so no test runs the real compiler. Each
stub appends one line per call to `$STUB_LOG`, `<name> [<arg>]...`; the brackets keep
an argument holding a space visible.

- `compact`: `--version` prints `compact 0.2.0`; `compile [+V] --version` prints `V`, or
  `0.26.0`. A compile prints a redrawn row for `zeta`, then `alpha`, and writes
  `<out>/contract/index.js`. No rows under `--skip-zk` or with `NO_COLOR` set.
- `compact` by input file name: `*Killed*` dies by SIGKILL after writing, `*RowsFail*`
  prints rows then exits 3, `*Fail*` prints an error and exits 3, `*Empty*` prints no
  rows, `*Loud*` prints 1 MiB first.
- `compact` knobs: `STUB_NAME`, `STUB_FAIL_CALL=<n>`, `STUB_KILL_CALL=<n>`,
  `STUB_VANISH_AFTER=<n>`, `STUB_TTY=1` (logs the pty size), `STUB_ENV=1` (logs `TERM`,
  `NO_COLOR`, `COMPACT_DIRECTORY`, `SKIP_ZK`). The script header has the details.
- `compact-alt`: `compact` logging as `compact-alt`, to tell two configured compilers
  apart.
- `tsc`: writes `dist/index.js`, `dist/witnesses/W.js` and `dist/a/witnesses/X.js`.
  `STUB_TSC=warn|fail|kill`; `STUB_ENV=1`.
- `compact-mock-stub`: for `COMPACT_MOCK_BINARY`. Exits `$STUB_MOCK_EXIT` (default 0), or
  dies by SIGKILL on `kill`; `STUB_ENV=1`.

`tripwire/` holds `sh`, `bash`, `script`, `find`, `cp`, `rm` and `mkdir`. Put first on
`PATH`, each logs `tripwire <name>` and exits 97, proving the binaries spawn none of them.

## Cases

One directory per case: the inputs, and per run two expectations under `expected/`.

- `<run>.txt`: the exit code, stdout, stderr and the stub calls, with the run's root as
  `<root>` and `bin/` as `<bin>`.
- `<run>/`: every file the run created or changed, at its path. `circuit-info.json`
  has `generatedAt` masked.

The root `.gitignore` hides `artifacts/` and `dist/`, so fixtures spell those path
segments `_artifacts` and `_dist`. The harness maps them both ways.

- `compiler`: `src/Alpha.compact` and `src/token/Zeta.compact`. Runs `default`,
  `hierarchical`, `usage-error`; most `tests/compiler.rs` tests reuse its inputs.
- `first-failure`: `Alpha`, `Fail`, `Zeta`; the run stops at `Fail`.
- `mock`: a `compact.toml` with `[[mock.rules]]` for `lib/*`. The mock build runs in
  process before the compile.
- `mock-failure`: `mock` plus `lib/Fail`, whose mock compile fails.
- `builder`: a `contracts/` project (`package.json`, `tsconfig.build.json`, a mock
  source, a nested source, `src/artifacts/` with a dotfile) and `extra.txt` beside it.
  Builder runs start in `contracts/`. Runs `default` and `full`.

## Bless

After an intended change to the output, rewrite the expectations of the affected test
binary and review the diff. Run one thread: a bless rewrites `expected/` while other
tests copy the same case.

```sh
COMPACT_BUILD_BLESS=1 cargo test -p compact-build --test compiler -- --test-threads=1
```
