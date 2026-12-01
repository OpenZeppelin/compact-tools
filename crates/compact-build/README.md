# compact-build

`compact-compiler` and `compact-builder` for Compact projects, ported from the bins of
[`packages/cli`](../../packages/cli) and the library in
[`packages/builder`](../../packages/builder). `compact-compiler` compiles every
`.compact` file under a source directory with `compact compile` and writes
`circuit-info.json` beside each artifact. `compact-builder` runs the same compile, then
assembles `dist/`. Both take the TypeScript bins' flags and write the same layout. The
library `compact_build` holds each binary minus `main`.

## Install

- No npm wrapper yet. From a checkout: `cargo install --path crates/compact-build`.
- The TypeScript bins of `@openzeppelin/compact-cli` remain available, under the same
  names. Whichever comes first on `PATH` runs.
- Unix only.
- Needs `compact` on `PATH` (or `COMPACT_BUILD_COMPACT_BIN`). `compact-builder` also
  needs `tsc` on `PATH`.

## Usage

```text
compact-compiler [+<VERSION>] [--src <DIR>] [--dir <DIR>] [--out <DIR>] [--hierarchical] [--exclude <GLOB>]... [--only <GLOB>]... [--skip-zk] [--no-mocks] [COMPILER ARGS]...
compact-builder  [+<VERSION>] [--src <DIR>] [--dir <DIR>] [--out <DIR>] [--hierarchical] [--exclude <GLOB>]... [--only <GLOB>]... [--skip-zk] [--clean-dist] [--copy <PATH>]... [COMPILER ARGS]...
```

| Option | Effect |
|---|---|
| `--src <DIR>` | Source root. Default `src`. |
| `--dir <DIR>` | Compile only `<src>/<DIR>`. A missing one exits 2. An empty value counts as none. |
| `--out <DIR>` | Artifact root. Default `artifacts`. |
| `--hierarchical` | Keep the source tree under `--out`, and under `dist/` for `compact-builder`. |
| `--exclude <GLOB>` | Skip matching files. Repeatable. |
| `--only <GLOB>` | Take only matching files; `--exclude` still applies. Repeatable. |
| `--skip-zk` | Forwarded to `compact compile`. |
| `+<VERSION>` | Passed to every `compact compile` and to the toolchain version call. The last one wins; a bare `+` counts as none. |
| `--no-mocks` | `compact-compiler`: skip the [mock build](#mock-build). `compact-builder` forwards it to `compact compile`, which rejects it. |
| `--clean-dist` | `compact-builder`: delete and recreate `dist/` after the compile. |
| `--copy <PATH>` | `compact-builder`: copy a file into `dist/`. Repeatable. |
| `--help`, `-h`, `--version` | Print the usage or `<bin> <crate version>` and run nothing. |

Arguments:

- A value flag takes the next argument unless it starts with `--`: `--dir --skip-zk` is
  a usage error, `--exclude -x` excludes `-x`.
- The last `--src`, `--dir` and `--out` win.
- Only these exact spellings are flags. `--dir=x`, `-d` and any other argument, `--`
  included, go to every `compact compile` verbatim and in order: never split, joined,
  re-quoted or deduplicated.
- Each compile runs `compact compile [+<VERSION>] [--skip-zk] [ARGS]... <src>/<file> <artifact dir>`.
  `SKIP_ZK=true` adds the first `--skip-zk`, ahead of any typed one.
- `compact-compiler` prints its usage after a usage error; `compact-builder` does not.

```console
$ compact-compiler --hierarchical --skip-zk --dir token +0.36.0
ℹ [COMPILE] Compact compiler started
ℹ [COMPILE] TARGET_DIR: token
ℹ [COMPILE] Compact developer tools: <compact --version>
ℹ [COMPILE] Compact toolchain: <compact compile +0.36.0 --version>
ℹ [COMPILE] Using toolchain version: 0.36.0
ℹ [COMPILE] Found 1 .compact file(s) to compile in token/
- [COMPILE] [1/1] Compiling token/Zeta.compact
✔ [COMPILE] [1/1] Compiled token/Zeta.compact
```

Output:

- stderr: the `ℹ`, `-`, `✔`, `✖` and `⚠` progress lines, and discovery errors.
- stdout: the circuit list of each compile, a failed compile's output, the usage, the
  version, `tsc` output, and the mock build's `wrote`/`compiled` lines.
- Colour only on a terminal, and only while `NO_COLOR` is unset or empty.
- A failed write to stdout or stderr never changes the exit code, except in the mock
  build: it stops there with exit 2.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Every step succeeded. Also: `--help`, `--version`, and a search directory with no `.compact` file. |
| 1 | A compile or `tsc` ran and failed, a signal kill included; a source whose name is not UTF-8; or the mock build exited 1. |
| 2 | Usage error, unreadable `compact.toml`, missing `compact` or failed version call, missing `--dir`, a compiler or `tsc` that cannot start, a mock build that exits other than 0 or 1, is killed by a signal or cannot start, a write or copy that fails, a copy that would leave `dist/`. |

## Environment

| Variable | Effect |
|---|---|
| `SKIP_ZK` | Exactly `true` adds `--skip-zk`. Any other value is ignored. |
| `COMPACT_BUILD_COMPACT_BIN` | The `compact` executable. Default `compact`. Empty counts as unset. A relative path holding `/` resolves against the cwd. |
| `COMPACT_MOCK_BINARY` | Spawn this `compact-mock` for the mock build instead of running it in process. Empty counts as unset. |
| `COMPACT_MOCK_COMPACT_BIN` | The `compact` executable of the in-process mock build. Default `COMPACT_BUILD_COMPACT_BIN`. An empty value is kept, as `compact-mock` keeps it. |
| `NO_COLOR` | Set and non-empty: no colour. |

- Each compile runs under a 500 by 200 pty with `TERM=xterm-256color` and without
  `NO_COLOR`: compactc prints its circuit rows only to a terminal. `portable-pty` also
  sets `SHELL`, from the passwd entry when it is unset.
- Every other child (version calls, `tsc`, a spawned mock build) inherits the
  environment unchanged.

## Output layout

```text
<out>/<Contract>/                     default
<out>/<subdir>/<Contract>/            --hierarchical
<out>/<...>/<Contract>/circuit-info.json
```

- `<subdir>` is the source's directory under `--src`. A file at the root of `--src` stays
  flat under `--hierarchical`.
- Flat, two sources with one stem share one directory.
- The path is joined lexically: a `..` in `--dir` with `--hierarchical` puts the
  artifact outside `--out`.
- `circuit-info.json` is written when the compile exits 0 and printed at least one
  circuit row. compactc prints none under `--skip-zk`, so no file then.
- It is written through a symlink at its path, a dangling one included, as Node wrote it.
- It holds `generatedAt`, `source` (the path under `--src`) and `circuits` (`name`, `k`,
  `rows`). A rerun replaces it; a failed compile leaves the old one.
- compactc writes the rest of the directory.

## Compile

1. The [mock build](#mock-build), `compact-compiler` only.
2. `compact --version` (failure: `'compact' CLI not found`), `compact --version`,
   `compact compile [+<VERSION>] --version`.
3. A missing `--dir` exits 2. A missing `--src` without `--dir` is reported on stderr,
   then warns and exits 0.
4. Discovery walks the search directory in name byte order, a subdirectory at its
   position. It skips symlinks. An unreadable directory, or one whose name is not UTF-8,
   is reported and skipped.
5. One compile per file, in that order. The first failure stops the run. A file whose
   name is not UTF-8 fails with exit 1 when its turn comes, without a compiler call.

## Globs

| | Compile (discovery) | `compact-builder` copy to `dist/` |
|---|---|---|
| Syntax | `*` any run, `/` included; `?` one character; the rest literal | `fnmatch(3)`: also `[...]` sets and ranges, and `\` escapes |
| Glob with `/` matches | the path `<src>/<file>`, normalized: `src/a/B.compact` | the path as `find <src>` prints it, `<src>` as typed: `./src/a/B.compact` |
| Other globs match | the file name | the file name |

- So `--src ./src --exclude 'src/archive/*'` skips the archive in the compile but copies
  it to `dist/`.
- Copy excludes: the `--exclude` globs when given; else none when `--only` is given;
  else `Mock*` and `*.mock.compact`. `--only` globs are the copy includes.

## Mock build

`compact-compiler` reads the nearest `compact.toml` at or above the cwd. A directory of
that name is skipped. A file that does not parse exits 2, in both bins.

With a `[mock]` table:

- The compile excludes `*/<tail>/artifacts/*` and `*.fragment.compact`. `<tail>` is
  `[mock].test_dir` after `{dir}/`; default, and fallback for a malformed value, `test`.
- Before the compile, `compact-mock build` runs in process with `+<VERSION>`,
  `--skip-zk`, `--dir <search dir>`, each `--only`, `--config <compact.toml>`, and the
  forwarded arguments after `--`. Never `--exclude`, `--out` or `--hierarchical`.
- `COMPACT_MOCK_BINARY` spawns that binary with the same arguments, stdio inherited.
- A failed mock build stops the run before any compile: exit 1 when it exits 1, else 2.
- `--no-mocks` skips the build and keeps the excludes.
- A missing search directory skips the build; the compile reports it.

`compact-builder` never builds mocks. It always applies the two excludes to its compile
and its copy, with tail `test` when there is no `[mock]` table.

## compact-builder

After a successful compile, in this order. A failed compile runs no step and leaves
`dist/` alone. `dist` is always `<cwd>/dist`; `--out` never moves it. Copies follow a
symlink at `dist` or at a destination, as `cp` does, but never a dangling one. A FIFO or
device at a destination is a copy error.

1. `--clean-dist`: removes `dist/` and recreates it. A `dist` symlink is unlinked, its
   target kept. This runs after the compile, so with `--out dist --clean-dist` no
   compiled artifact stays in `dist/`.
2. `tsc --project tsconfig.build.json` from `PATH`, in the cwd. Its output prints after
   the step.
3. Copies each top-level entry of `<src>/artifacts` not starting with `.` into
   `dist/artifacts`. It reads `<src>/artifacts`, never `--out`. Symlinks are recreated,
   special files skipped, errors ignored; `dist/artifacts` is created even with no
   source. As `cp -Rf` does, it removes a destination file it cannot open, and an entry
   a symlink replaces, through a `dist` symlink too. A source directory that is
   `dist/artifacts` itself is skipped.
4. Removes every `witnesses` directory under `dist/`, following no symlink.
5. Copies the selected `.compact` files of all of `<src>`; `--dir` does not narrow it.
   Flat: to `dist/<name>`, the last same-named file in name order winning, errors
   ignored. `--hierarchical`: to `dist/<path under src>`; a path holding `..` fails the
   step before any copy, and only a failed copy of the last file fails it. A `--src`
   with a trailing `/` keeps its own name: `--src src/` copies to `dist/src/...`.
6. `--copy`: each regular file, symlinks followed, to `dist/<file name>`. Missing paths
   and directories are skipped.

```sh
compact-builder --hierarchical --out dist --clean-dist --exclude '*/archive/*' --copy package.json
```

This leaves `.compact` sources, `tsc` output, `dist/artifacts` and `dist/package.json` in
`dist/`, and no compiled contract. The `--exclude` replaces the default copy excludes, so
`Mock*` sources are copied too.

## Differences from the TypeScript bins

- `--help`, `-h` and `--version` are answered locally; the TS bins forwarded them to
  every compile.
- Exit codes 1 and 2 instead of always 1.
- An argument that is not UTF-8 exits 2 before anything runs; Node decoded it lossily
  and ran.
- Forwarded arguments reach `compact compile` verbatim, never re-split by a shell.
- A source or artifact path starting with `-` or `+` reaches `compact compile` as
  `./-...` or `./+...`, so it is never read as an option or a version.
- Files are discovered in sorted order.
- A `.compact` file whose name is not UTF-8 fails its compile with exit 1 and no
  compiler call; TS passed the lossy name to `compact`, which failed.
- No spinner animation: a step prints its start line, then its outcome line.
- `FORCE_COLOR` is not read: colour needs a terminal.
- The pty sets `TERM` and removes `NO_COLOR`, so `circuit-info.json` is written in
  environments where the TS bins wrote none. `portable-pty` also sets `SHELL`.
- A compile killed by a signal reports `code null`; under `script` TS reported `137`.
- A hierarchical copy that would leave `dist/` is an error.
- The flat copy keeps the last same-named file in name order; TS kept the last in
  `find` order.
- The copy filter's `[...]` takes no POSIX class such as `[[:alpha:]]`, which
  `find -name` did, and a trailing `\` matches a literal `\`.
- A copied file gets its source's mode bits; `cp` applied the umask to a new file and
  kept an existing file's mode.
- A FIFO or device at a copy destination is a copy error; `cp` opened it and blocked.
- A copy onto its own source, as under `--src dist`, is skipped as a failed copy before
  anything is opened; `cp` failed it too, with another message.
- The artifact copy skips FIFOs and devices, which `cp -R` recreated, and creates its
  directories with the default mode, where `cp -R` kept the source's.
- The artifact copy skips the source directory that is `dist/artifacts` itself. `cp -R`
  copied the same files and also left an empty directory at the point where it stopped.
- Error details carry OS error text instead of Node's error object.
- A copy step that skips a file prints a `skipped <what>: <why>` line in this crate's
  wording, where TS printed the shell tool's message. Where TS sent `cp` errors to
  `/dev/null`, per-file skips stay silent.
- A spawned mock killed by a signal other than the twelve POSIX ones is named
  `signal <n>`; Node named every signal.
- The mock build runs in process; `@openzeppelin/compact-mocker` is not needed.
- A spawned `COMPACT_MOCK_BINARY` gets `--dir`, `--only` and `--config` as one
  `--flag=value` argument when the value starts with `-`, so `compact-mock` accepts it.

## Tests

```sh
cargo test -p compact-build
```

The suite runs both binaries against stub `compact`, `tsc` and `compact-mock`
executables, never the real toolchain. `COMPACT_BUILD_BLESS=1` rewrites the expectations
instead of comparing them. [`tests/fixtures/README.md`](tests/fixtures/README.md) lists
the stubs and cases and the bless command.
