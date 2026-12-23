# compact-test

A test runner for TypeScript spec files written against vitest's API. Each spec file
runs in its own [`compact-engine`](../compact-engine) runtime, with no Node process.
Spec files, simulators and witnesses stay in TypeScript, unchanged.

- It covers what contract unit specs use: `describe`, `it`, hooks, `expect` with 22
  matchers, and a small `vi` subset. Everything else throws, naming itself.
- It replaces nothing yet. The packages of this repository keep their vitest configs,
  scripts and dependencies.
- No watch mode, coverage, snapshots, fake timers or editor integration.

## Install

- From a checkout: `cargo install --path crates/compact-test`. No npm wrapper and no
  release binary.
- The build downloads a prebuilt V8 unless `RUSTY_V8_ARCHIVE` names a local copy; see
  [`compact-engine`](../compact-engine/README.md#pinned-versions).
- Only Linux x86_64 is tested.

## Quick start

`test/add.test.ts`, in a project with no `compact.toml`:

```ts
import { describe, expect, it } from 'vitest';

const add = (a: number, b: number): number => a + b;

describe('add', () => {
  it('adds two numbers', () => {
    expect(add(1, 2)).toBe(3);
  });

  it.each([
    [0, 0, 0],
    [-1, 1, 0],
  ])('add(%i, %i) is %i', (a, b, sum) => {
    expect(add(a, b)).toBe(sum);
  });

  it.todo('adds bigints');
});
```

From the project directory:

```sh
compact-test
```

```text
 RUN  compact-test 0.1.0  /path/to/project

 ✓ test/add.test.ts > add > adds two numbers 0ms
 ✓ test/add.test.ts > add > add(0, 0) is 0 0ms
 ✓ test/add.test.ts > add > add(-1, 1) is 0 0ms
 □ test/add.test.ts > add > adds bigints

 Test Files  1 passed (1)
      Tests  3 passed | 1 todo (4)
   Start at  06:18:12 UTC
   Duration  0.02s
```

`vitest` needs no install: the module is built into the binary. `tests/readme.rs` runs
this spec and compares the output, with the root, version, durations and clock masked.

## CLI

```text
Runs TypeScript spec files in compact-engine, in place of vitest

Usage: compact-test [OPTIONS] [FILTER]...

Arguments:
  [FILTER]...  Run only files whose root-relative path contains one of these

Options:
  -t, --test-name-pattern <REGEX>  Run only tests whose `ancestor > title` matches this JS regular expression
  -j, --jobs <N>                   Files run at once [default: the CPU count, at most 8]
      --test-timeout <MS>          Test timeout in ms, over `[test] test_timeout`
      --hook-timeout <MS>          Hook timeout in ms, over `[test] hook_timeout`
      --root <DIR>                 Where `compact.toml` discovery starts [default: the current directory]
      --json <PATH>                Also write the JSON report to this file; `-` writes it to stdout instead of the terminal report
      --pass-with-no-tests         Exit 0 when no file matches, or no test matches `--test-name-pattern`
      --color <WHEN>               When to colour the output [default: auto] [possible values: auto, always, never]
      --write-types <DIR>          Write the built-in simulator's types into this directory and exit, reading no config and running no spec
  -h, --help                       Print help (see more with '--help')
  -V, --version                    Print version
```

- No subcommand: `compact-test` stands for `vitest run`.
- `FILTER`: a substring of the root-relative, `/`-separated path. A leading `./` is
  dropped; an absolute path under the root is made relative. A file is kept when it
  contains any filter.
- `-t`: compiled with JS `new RegExp` before any spec code runs, and tested against the
  test's `describe` names and title joined with `" > "`. A test it does not match is
  `skipped`. An invalid pattern fails every file with a load error.
- `-j`: never more workers than files. `0` is refused.
- `--root`: relative to the current directory. Specs still see the invocation directory
  as `process.cwd()`.
- `--json <PATH>`: written after the run, beside the terminal report. With `-`, stdout
  holds only the JSON: no terminal report and no spec console output.
- `--test-timeout`, `--hook-timeout`: 1 to 2147483647 ms.
- `--color auto`: colour when stdout is a terminal and `NO_COLOR` is unset or empty.
- `--write-types <DIR>`: writes the [types set](#the-built-in-simulator) relative to the
  current directory and exits 0. It reads no `compact.toml`, so an invalid one does not
  block it, and runs no spec. `--help` and `--version` beside it win, as with every
  flag; any other argument beside it is an argument error (exit 2). A leading `..` in
  the directory resolves against the real current directory; a `..` after a directory
  name (`nope/..`) is refused. A refusal or a write error exits 2 naming the path.
- A config, root or report error prints `compact-test: <reason>` to stderr; an argument
  error prints clap's message.
- A run where nothing ran says why on stderr, with or without `--pass-with-no-tests`:
  `compact-test: no test file matched the filters: <filters>`, `compact-test: no test
  file matched [test] include`, or `compact-test: no test matched -t "<pattern>"`.

Exit codes:

| Code | When |
|---|---|
| 0 | At least one file ran and none failed; skipped and todo tests count as fine. Also: no file, or `-t` selecting no test, with `--pass-with-no-tests`; `--help`; `--version` |
| 1 | A test failed; a file failed (load error, suite error, empty file or `describe`, unhandled error, stopped, engine error); no file matched; `-t` selected no test |
| 2 | Invalid arguments; an unreadable or invalid `compact.toml`; an unreadable `--root`; a `--json` file that cannot be written |

## Configuration

The `[test]` table of `compact.toml`, with every key at its default:

```toml
[test]
include = ["**/*.{test,spec}.{ts,mts,js,mjs}"]
exclude = ["**/node_modules/**", "**/.git/**"]
test_timeout = 5000
hook_timeout = 10000
simulator = "builtin"

[test.env]
MIDNIGHT_BACKEND = "dry"
```

| Key | Default | Rule |
|---|---|---|
| `include` | vitest's default, without `cjs`, `cts`, `jsx`, `tsx` | Globs relative to the file's directory. `[]` is refused |
| `exclude` | vitest's default | Replaces the default when given. A directory it matches is not entered |
| `test_timeout` | `5000` | ms, 1 to 2147483647 |
| `hook_timeout` | `10000` | ms, 1 to 2147483647 |
| `simulator` | built-in, with a notice | `"builtin"` or `"installed"`. See [the built-in simulator](#the-built-in-simulator) |
| `[test.env]` | none | String values, set on top of the host environment. A key that is empty or holds `=` or NUL is refused |

Discovery:

- From `--root` or the current directory, walk up to the first `compact.toml`. With a
  `[test]` table, its directory is the root. Without one, or with no file at all, the
  start directory is the root and the defaults apply. A `[test]` table further up is
  never read.
- That first file must parse, `[test]` or not. Another table in it is ignored; an
  unknown key or a wrong type inside `[test]` is an error.
- Globs: `*` stays within one path segment, `**` crosses them, `{a,b}` alternates.
- Symlinks are not followed. A link that could hold a spec of the run is skipped with
  `compact-test: skipped symlink <path> (symlinks are not followed)` on stderr: a link to
  a file that `include`, `exclude` and the filters keep, or a link to a directory that
  `exclude` keeps and, given filters, one names it or a path under it. The exit code is
  unchanged. Files are listed and reported in byte order of their root-relative path.
- Timeouts apply in this order, the last winning: `[test]`, the CLI flag, a `describe`
  timeout (inherited), the test's own.

Errors, each exit 2 before any spec runs:

| Case | Message |
|---|---|
| Unreadable file | `cannot read config <path>` |
| Not TOML, unknown key, wrong type | `cannot parse config <path>: ` and the TOML error, which names the line and key |
| `include = []` | `config <path>: [test] include is empty` |
| Bad glob | `config <path>: invalid glob "<glob>"` |
| Timeout out of range | `config <path>: [test] test_timeout must be 1 to 2147483647 ms` |
| Bad `[test.env]` key | `config <path>: [test.env] key "<key>" is invalid` |
| Bad `simulator` | `config <path>: [test] simulator must be "builtin" or "installed", not "<value>"` |

Environment:

- A spec's `process.env` is the host environment, then `[test.env]` on top. A variable
  whose name or value is not UTF-8 is skipped. vitest's `VITEST` and `NODE_ENV` are not
  set.
- `CI` set to anything but empty, `false` or `0`: a `.only` fails its tests (see
  [differences](#differences-from-vitest)).
- `process.cwd()` is the invocation directory.
- `vi.mock` writes its generated modules under the OS temp directory, one directory per
  file, removed when the file ends. The temp directory is `TMPDIR`, or `/tmp` when
  `TMPDIR` is empty or relative. Nothing is written into the project unless `TMPDIR`
  is inside it, which is not refused.

## Test API

Import it from `vitest`:

```ts
import {
  afterAll,
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  test,
  vi,
} from 'vitest';
```

`suite`, `bench`, `assert`, `chai`, `expectTypeOf`, `assertType`, `onTestFailed`,
`onTestFinished` and `inject` are exported and throw `compact-test: <name> is not
supported` when called.

### Suites and tests

| Form | Rule |
|---|---|
| `describe(name, fn)`, `(name, fn, timeout)`, `(name, { timeout }, fn)` | The same three forms for `it` and its alias `test`. A name is a string, or a function standing for its `name` |
| `.skip`, `.only`, `.todo`, `.skipIf(cond)`, `.runIf(cond)`, `.each(rows)` | On `describe` and `it`, chainable: `describe.skipIf(c).each(rows)` |
| `it(name)` with no function | `todo`; with `.only`, it fails: `Test function is not found` |

- An options object takes `timeout` only. Any other key, own or inherited, fails the
  file at load: `compact-test: test option '<key>' is not supported`. An options object
  after the function fails it too, as in vitest.
- A `describe` callback must be synchronous. One that returns a promise is a suite
  error; its tests still run.
- A test function receives a context that throws on any read.
- `describe`, `it` and the hooks throw when called while tests run.
- Status, in order:
  1. The test's own `.todo` or `.skip`.
  2. The nearest `describe.todo` or `describe.skip`: tests inside a `describe.todo` are
     `todo`, unless skipped themselves.
  3. `.only` anywhere in the file: tests not under a `.only` are `skipped`. In one chain
     `.only` wins over `.skip`, `.todo`, `.skipIf` and `.runIf`; a skip above it wins.
     `.only` limits its own file.
  4. `-t`, on top.
- A `describe` with no test under it is a suite error, `No test found in suite <name>`,
  even when every test beside it is skipped or filtered out by `-t`; its `beforeAll` and
  `afterAll` still run. Its own `.skip` or `.todo`, a `.skip` or `.todo` above it, or a
  `.only` in its file that it is not under, hides it. Leaving out the function does
  not. A file that registers nothing fails with `No test suite found in file <path>`.

### Hooks

`beforeAll`, `afterAll`, `beforeEach`, `afterEach`, each `(fn, timeout?)`.

- `beforeAll` runs before the first test of its scope that runs; `afterAll` after the
  last, and only when a test under it ran or an empty `describe` under it reported.
- Per test: every `beforeEach` from the outermost scope in, the body, every `afterEach`
  from the innermost scope out in reverse order, then the functions the `beforeEach`
  hooks returned, in reverse.
- A function `beforeAll` returns runs after that scope's `afterAll` hooks.

| Hook fails | Effect |
|---|---|
| `beforeAll` | The scope's tests are `skipped` and the suite errors. Its `afterAll` still runs |
| `beforeEach` | The test fails with the hook's error. The remaining `beforeEach` hooks and the body do not run; `afterEach` does |
| `afterEach` | The test fails. Its own error stays first, the hook's follows |
| `afterAll` | Tests keep their status; the suite errors, so the file fails |

### `each`

`it.each(rows)(name, fn)` and `describe.each(rows)(name, fn)` register one test or suite
per row. An array row is spread into the specifiers and the arguments; any other row is
one argument. An empty table registers nothing. A tagged template table throws.

| In the name | Becomes |
|---|---|
| `%s` | The value: strings bare, `-0` kept, bigints as `1n`, objects as `{ a: 1 }` |
| `%d`, `%i` | `Number(v)`, `parseInt(v)` |
| `%f` | `parseFloat(v)`, `-0` kept |
| `%j` | `JSON.stringify(v)`. A bigint fails the file at load |
| `%o` | A string quoted, else as `%s` |
| `%#`, `%$` | The row index from 0, from 1 |
| `%%` | `%` |
| `$name`, `$a.b`, `$0` | A key path of an object row, or an index of an array row, as `%s` would show it. A string over 40 UTF-16 units becomes its first 39 and `…` (a high surrogate the cut leaves alone is dropped); `%s` is never cut |

The titles render as vitest 5.1.1 rendered them in the recorded fixtures.

### Timeouts

- Defaults: 5000 ms per test, 10000 ms per hook. Every timeout, from the test API, the
  CLI or `[test]`, must be 1 to 2147483647 ms. Out of range in the test API, the file
  fails at load naming the test.
- An async body still pending at its timeout fails with
  `TestTimeoutError: Test timed out in <n>ms.` (`HookTimeoutError: Hook timed out in
  <n>ms.` for a hook). Its continuation keeps running, and the next test starts.
- A sync body that returns after its timeout fails the same way.
- A sync body that never returns is stopped at its timeout plus the larger of its
  timeout and 1 s, and stops its file; see [stopped files](#stopped-files). The same
  holds for hooks and for a timer callback that spins between tests.
- Loading a spec, its imports and `describe` bodies included, is stopped after 60 s.
- Every duration comes from Rust: a spec that stubs `Date.now` or `performance.now`
  neither trips nor hides a timeout.

### Matchers

| Matcher | Rule |
|---|---|
| `toBe` | `Object.is` |
| `toEqual` | Deep equality, below |
| `toStrictEqual` | Deep equality, strict |
| `toThrow`, `toThrowError` | No argument: any throw. A string: a substring of the message. A `RegExp`: tests the message. A class: `instanceof`. An `Error`: deep equality with the thrown value, as `toEqual`. `expect.any(...)`: matched against the thrown value. A thrown string is its own message. A string or a `RegExp` fails on a thrown value with no `message` (`42`, `{}`) and passes on a falsy one (`null`, `undefined`, `0`), with or without `.not`, as in vitest. A string against a `message` with no `indexOf` (`5`, `null`, `{}`) throws chai's `TypeError`, with or without `.not`, as in vitest |
| `toBeInstanceOf` | `instanceof` |
| `toHaveLength` | `size` of a `Map` or `Set`, else `length` |
| `toMatch` | A string actual; a `RegExp` (from `lastIndex` 0) or a substring |
| `toContain` | A string: substring. An array or typed array: `indexOf` (`===`). A `Set` or another iterable: `===` over its members, so a `Set` never holds `NaN` |
| `toMatchObject` | Every key of the expected object is `in` the actual and matches, recursively. Arrays need equal length |
| `toHaveProperty(path, value?)` | A key that equals the whole path wins, else `a.b`, `a[1]` or an array of keys. Inherited keys count. The value compares with `toEqual` |
| `toBeTypeOf` | `typeof` |
| `toBeDefined`, `toBeUndefined`, `toBeNull` | Strict checks |
| `toBeGreaterThan`, `toBeGreaterThanOrEqual`, `toBeLessThan`, `toBeLessThanOrEqual` | `number` or `bigint` on both sides |
| `toHaveBeenCalled()` | At least one call of a `vi.fn()` or a spy |
| `toHaveBeenCalledWith(...args)` | Some call of a `vi.fn()` or a spy had the same argument count and deeply equal arguments |
| `toHaveBeenCalledTimes(n)` | Exactly `n` calls |

Deep equality (`toEqual`, `toStrictEqual`, `toHaveBeenCalledWith`, the leaves of
`toMatchObject`):

- An asymmetric matcher on either side decides.
- `Object.is` for primitives: `NaN` equals `NaN`, `0` differs from `-0` at any depth,
  `1n` differs from `1`.
- Two objects whose `Object.prototype.toString` tags differ are unequal: a `Promise`, an
  `ArrayBuffer` or a `DataView` never equals `{}`.
- Functions by identity. `Date` by time, `RegExp` by source and flags, a boxed primitive
  by value, a `URL` by `href`, an `Error` by prototype, `name`, message, `cause` when
  the expected error has one (and an `AggregateError`'s `errors`), then its keys.
- Arrays, typed arrays, `Map` and `Set` need the same constructor: a `Uint8Array` never
  equals a `Buffer`. `Map` and `Set` compare without order. Arrays and typed arrays then
  compare their other own keys, such as a match result's `index`.
- Any other object with `Symbol.iterator` on both sides needs the same constructor and
  equal members in order, then equal keys.
- `toStrictEqual` compares two `ArrayBuffer`s or two `DataView`s byte by byte; `toEqual`
  does not, as in vitest.
- Other objects compare own enumerable keys, symbols included. `toEqual` drops keys
  whose value is `undefined`, lets a hole equal `undefined` and ignores the prototype.
  `toStrictEqual` does none of these.
- A cycle equals a cycle at the same depth.

Matcher arguments:

- A matcher throws for an argument it cannot judge, such as `toMatch(5)` or
  `toHaveLength('1')`: the test fails, and `.not` never turns that into a pass. Most
  are `TypeError`s; a non-function `toThrow` actual, a non-constructor
  `toBeInstanceOf` argument and a value with no `length` fail as `AssertionError`s.
- Messages follow vitest's for each recorded case; diffs are compact-test's own. Values
  show nested 6 levels deep, then `[Object]` or `[Array]`, never truncated.
- An unknown matcher or `expect` member throws `compact-test: expect(...).<name> is not
  supported` or `compact-test: expect.<name> is not supported`.

### `expect` modifiers

- `expect(actual, message)`: `message: ` prefixes every failure.
- `.not` inverts the verdict. A second `.not` on one chain throws `compact-test: .not.not
  is not supported`.
- `.resolves` takes a promise. `.rejects` takes a promise, or a function it calls. Any
  other value throws `You must provide a Promise to expect() when using .<mode>, not
  '<type>'.`, and `.resolves` never calls a function. The settled value, or the
  rejection reason, is the actual: `rejects.toThrow('x')` matches a rejected string
  too. A function that throws at once fails the test with that error.
- An assertion through `.resolves` or `.rejects` returns a thenable. One never awaited
  fails its test: with its own error when it failed, else with vitest's "was not
  awaited" error.
- `expect.any(C)`: `String`, `Number`, `Boolean`, `BigInt` and `Symbol` match the
  primitive or a boxed value, `Function` any function, `Object` anything whose
  `typeof` is `object` (`null` included), any other class by `instanceof`.

### `vi`

| Member | Rule |
|---|---|
| `vi.fn(impl?)` | A mock function named `Mock`, with the implementation's `length` and own properties. `mock.calls`, `mock.results`, `mockImplementation`, `mockResolvedValue`, `mockResolvedValueOnce`. A call takes the next `*Once` value, then the implementation, else returns `undefined`. Under `new` it constructs with the implementation, whose prototype sits behind the mock's |
| `vi.spyOn(object, key)` | Replaces the function at `key` with a mock that calls it with the same `this`, or constructs with it under `new`, as an own property with the found property's flags. The mock takes the original's `name`, `length` and own properties. A key holding a mock returns that mock. `mockRestore()` puts back the exact descriptor (deletes the own property an inherited function got) and starts new call arrays. vitest's errors for a missing key (`on the function` for a function or class, `on the object` otherwise; `fetch` on `globalThis` excepted, see [differences](#differences-from-vitest)), a non-function and a non-object; a frozen property throws V8's `TypeError` |
| `vi.hoisted(f)` | Returns `f()`. Nothing is hoisted |
| `vi.clearAllMocks()` | Starts new call and result arrays for every mock of the file; implementations and queues stay. An array read before keeps what it held |
| `vi.restoreAllMocks()` | Restores every spy of the file as `mockRestore` does, again for one `mockRestore` already restored, but keeps their calls and implementations. `vi.fn` mocks are untouched |
| `vi.mock(specifier, factory)` | Every later import of exactly `specifier` gets the object `factory` returns |

- Every mock's calls and results are cleared before each test, as under vitest's default
  `clearMocks`.
- The call matchers name a spy by its key (`expected "add" to be called ...`) and a
  `vi.fn` as `vi.fn()`, as vitest does.
- Other mock methods (`mockReturnValue`, `mockClear`, `mockReset`, ...) throw when
  called, and so does `mockRestore` on a `vi.fn`. Other `vi` members (`useFakeTimers`,
  `stubEnv`, `isMockFunction`, ...) throw when read.

`vi.mock` limits:

- Bare package specifiers only: an empty one, one starting with `.` or `/`, and a URL
  (`file:`, `node:`, `engine:`, ...) throw, and so do a Node builtin without its prefix,
  such as `fs` or `fs/promises`, and a `compact-test/internal/*` or
  `compact-simulate/internal/*` name. The runner's Rust side refuses the same, so no
  call past `vi.mock` registers anything else. A call with no factory, an async factory,
  or a factory that returns no object throws too.
- Only the exact specifier is replaced: `real-pkg/index.js` still imports the real file
  after `vi.mock('real-pkg', ...)`.
- Not hoisted. The factory runs at the call, once. A specifier any module imported
  before the call is refused, naming the importer. Import the code under test lazily,
  or after the call.
- The package does not need to be installed, and an installed one is never evaluated.
- A name the factory did not return fails a static import at link; read through a
  namespace it is `undefined`.
- `require` of a mocked specifier throws `ERR_REQUIRE_ESM`.

`src/wallet.ts` imports `fetchBalance` from `ledger-client`. The spec mocks the package,
then imports the code under test:

```ts
import { expect, it, vi } from 'vitest';

const { fetchBalance } = vi.hoisted(() => ({
  fetchBalance: vi.fn().mockResolvedValue(10),
}));

vi.mock('ledger-client', () => ({ fetchBalance }));

it('reads the balance through the mock', async () => {
  const { readBalance } = await import('./src/wallet.ts');
  await expect(readBalance('alice')).resolves.toBe(10);
  expect(fetchBalance).toHaveBeenCalledWith('alice');
  expect(fetchBalance).toHaveBeenCalledTimes(1);
});
```

With `import { readBalance } from './src/wallet.ts'` at the top instead, and the package
installed, the file fails at load:

```text
Error: compact-test: 'ledger-client' was imported by src/wallet.ts before vi.mock('ledger-client') ran; compact-test does not hoist vi.mock. Import the code under test with a dynamic import() after vi.mock
```

### Imports and Node

- `vitest` as a specifier, package `imports` aliases such as `#test-utils/*`, and `.js`
  specifiers that name `.ts` files.
- The `node:*` subset, the TypeScript rules and the differences from Node are
  [`compact-engine`'s](../compact-engine/README.md#host-surface).

### The built-in simulator

`@openzeppelin/compact-simulator` is built in: the binary embeds the package's
TypeScript sources ([`compact-simulate`](../compact-simulate)), so a spec importing it
needs no simulator package installed. Its imports of `@midnightntwrk/compact-runtime-v1`
still resolve from the project.

| `[test] simulator` | An installed copy Node would find from the importing module | Specs get |
|---|---|---|
| absent | yes | the built-in, and one stderr line per run naming the installed copy and its version |
| absent | no | the built-in |
| `"builtin"` | either | the built-in, with no notice |
| `"installed"` | yes | the installed copy |
| `"installed"` | no | `Cannot find package '@openzeppelin/compact-simulator'` |

- The notice: `compact-test: specs get the built-in @openzeppelin/compact-simulator
  <version>; the installed <version> at <path> is not loaded (set [test] simulator =
  "installed" to load it)`. It changes neither the exit code nor stdout. It also prints
  when the versions are equal: the embedded sources can be ahead of the npm release that
  shares their version. An unreadable `package.json` shows `unknown`.
- It is tied to use: it prints when the built-in first serves the package name to a
  project module, and names the copy found walking up from that module's directory, a
  copy installed below the root included. A run where no module imports the package name
  prints none.
- The version is shown with ASCII graphic characters only (`!` to `~`), cut at 32
  characters. A version with none left shows `unknown`.
- `compact-simulate/internal/*`, the per-file modules behind the package name, are as
  closed to specs as `compact-test/internal/*`.
- Types: `compact-test --write-types types/compact-simulator` writes the embedded
  sources (unchecked, `// @ts-nocheck`) behind a checked `index.ts` that imports
  `@midnightntwrk/compact-runtime-v1`. Point tsconfig `paths` for
  `@openzeppelin/compact-simulator` at `./types/compact-simulator/index.ts`, and run it
  again after upgrading `compact-test`. It replaces only files it wrote. A tsconfig that
  emits also emits the simulator files, and a `rootDir` that leaves the directory out
  fails with `TS6059`. Details in [`compact-simulate`](../compact-simulate/README.md#types).

## Reporting

### Default output

- A file's block prints when the file finishes, so with several jobs in completion
  order. Console output comes first, under `stdout | <file> > <test>` headings.
- One line per test: `✓` passed with its duration, `×` failed with the first line of
  its first error, `↓` skipped, `□` todo. A file error prints as a `×` line for the file
  or suite.
- Then the file and suite errors, each failed test with its errors, diff and stack
  frames, the unhandled errors, and the counts. `Start at` is UTC.
- An error's frames print from the top down to the first frame in a project file (a
  path under the root, outside `node_modules`), at most 5. When that frame is further
  down, it takes the fifth line. Frames of the runner and of the engine's own scripts
  are dropped. The JSON report keeps every other frame.
- `Test Files` counts a file that did not fail and ran no test (every test skipped or
  todo) as `skipped`.

Four files: a failed `toEqual`, a spec that throws at load, a test that spins past its
50 ms timeout, and a timer that throws while the next test waits:

```text
 RUN  compact-test 0.1.0  /path/to/project

 × fail.test.ts > balance > matches the ledger 1ms
   → expected { owner: 'alice', amount: 10 } to deeply equal { owner: 'alice', amount: 12 }
 ✓ fail.test.ts > balance > passes 0ms
 × load.test.ts
   → Error: setup failed
 ✓ unhandled.test.ts > schedules a throwing timer 1ms
 ✓ unhandled.test.ts > waits 22ms
 × stop.test.ts
   → Error: compact-test stopped the file: "spins" did not yield
 × stop.test.ts > spins 1051ms
   → Test timed out in 50ms.
 × stop.test.ts > never runs 0ms
   → not run: the file was stopped after "spins" timed out

⎯⎯⎯⎯⎯⎯⎯ Failed Suites 2 ⎯⎯⎯⎯⎯⎯⎯

  FAIL  load.test.ts
Error: setup failed
 ❯ load.test.ts:3:7

  FAIL  stop.test.ts
Error: compact-test stopped the file: "spins" did not yield

⎯⎯⎯⎯⎯⎯⎯ Failed Tests 3 ⎯⎯⎯⎯⎯⎯⎯

  FAIL  fail.test.ts > balance > matches the ledger
AssertionError: expected { owner: 'alice', amount: 10 } to deeply equal { owner: 'alice', amount: 12 }

- Expected
+ Received

  Object {
    "owner": "alice",
-   "amount": 12,
+   "amount": 10,
  }
 ❯ fail.test.ts:5:44

  FAIL  stop.test.ts > spins
TestTimeoutError: Test timed out in 50ms.
compact-test stopped the file: the test did not yield

  FAIL  stop.test.ts > never runs
Error: not run: the file was stopped after "spins" timed out

⎯⎯⎯⎯⎯⎯⎯ Unhandled Errors 1 ⎯⎯⎯⎯⎯⎯⎯

Uncaught Exception: Error: boom
 ❯ Timeout.<anonymous> (unhandled.test.ts:5:11)
This error was raised during "waits".

 Test Files  4 failed (4)
      Tests  3 failed | 3 passed (6)
     Errors  1 error
   Start at  06:22:53 UTC
   Duration  1.07s
```

### JSON

`--json` uses the field names of vitest's `--reporter=json`, so one parser reads both.

| Field | Value |
|---|---|
| `numTotalTestSuites` | Files plus `describe` blocks |
| `numFailedTestSuites` | Failed files |
| `numPassedTestSuites` | `numTotalTestSuites` minus `numFailedTestSuites` |
| `numPendingTestSuites` | `0` |
| `numTotalTests`, `numPassedTests`, `numFailedTests`, `numPendingTests`, `numTodoTests` | Test counts; pending means skipped |
| `numUnhandledErrors` | Not in vitest: the unhandled errors of the run |
| `startTime` | ms since the epoch |
| `success` | `true` exactly when the exit code is 0 |
| `testResults[]` | One per file, in path order: `name` (absolute), `status` (`passed` or `failed`), `message` (the file errors as `Name: message`, blank-line separated), `startTime`, `endTime`, `assertionResults`, `unhandledErrors` |
| `assertionResults[]` | `ancestorTitles`, `title`, `fullName` (space-joined), `status` (`passed`, `failed`, `skipped`, `todo`), `duration` (ms), `failureMessages` (`Name: message`, then the stack frames) |
| `unhandledErrors[]` | Not in vitest: `kind` (`exception` or `rejection`), `name`, `message`, `stack`, `test` (the running test's name joined with `" > "`, or `null`) |

### Unhandled errors

- An exception thrown in a timer, immediate or microtask, and a rejection nobody handled,
  are listed under the test that was running when they arrived, or under the file.
- The test keeps its status. The file fails, and so does the run.
- A spec's `process.on('uncaughtException')` or `process.on('unhandledRejection')`
  listener never runs.

### Stopped files

A file is stopped when a sync body, a hook, a timer between tests or the spec's loading
never yields; see [timeouts](#timeouts). Its runtime is ended, and then:

- the running test fails with its timeout error and
  `compact-test stopped the file: the test did not yield`;
- every test that had not run fails with `not run: the file was stopped after "<test>"
  timed out`;
- the file gets a `stopped` error naming what did not yield.

Other files keep running.

Other ways a file fails with no test run:

- The spec throws at load, a module is missing, or `-t` is invalid: a load error.
- A top-level `await` that never settles: `Top-level await promise never resolved`, at
  once.

## Differences from vitest

Each holds in the code today. Recorded against vitest 5.1.1 where a vitest column says
so; see [`tests/fixtures/recorded`](tests/fixtures/recorded/README.md).

| Case | compact-test | vitest |
|---|---|---|
| A file whose only failure is an unhandled error | `failed` in the report and the JSON, `success: false` | `passed` in the JSON (recorded); exit 1 in both |
| JSON file `message` for a failed `beforeAll` or an empty `describe` | The suite error | Empty |
| JSON suite counts on a failing run | `numFailedTestSuites` counts failed files | Counts the file and every `describe` above a failed test |
| Stack frames in the terminal report | Down to the first frame in a project file, at most 5 | Every frame, with a code excerpt at the first (seen in vitest 5.1.1, not a recorded fixture) |
| A timeout of `0` or `Infinity` | Refused: test API, CLI and `[test]` take 1 to 2147483647 ms | No timeout |
| `.only` with `CI` set | Every test under a `.only`, its own or a `describe.only`, fails without running: `[compact-test] Unexpected .only modifier. Remove it` | `it.only` fails with a `[Vitest]` message (recorded) |
| `.only` with `CI` set, left out by `-t` | Still fails; exit 1 | Still fails; exit 0 whether or not `-t` selected another test (recorded with none selected) |
| `describe.only` holding an `it.only` | Every test in the `describe` runs | Only the `it.only` runs; the others are `skipped` |
| `it.todo` left out by `-t` | `todo` | `skipped` |
| `describe(name)` with no function | Suite error: `No test found in suite <name>` | No error |
| `-t` selecting no test | Exit 1, unless `--pass-with-no-tests` | Exit 0 (recorded) |
| A spec file or directory reached through a symlink | Skipped, one stderr line per link | Run |
| A sync test that never returns | The file is stopped; its remaining tests fail as not run | Hangs |
| A spec that never finishes loading | Stopped after 60 s | Waits |
| A matcher argument of the wrong kind | Throws, so the test fails, under `.not` too | `toMatch(5)`, `toHaveLength('1')`, `toHaveProperty(1)` pass (recorded); other wrong kinds fail with chai's message |
| `toBeInstanceOf` of an object with `Symbol.hasInstance` | Fails: needs a constructor | Uses `Symbol.hasInstance` |
| `toEqual` of an `Array` subclass instance and `[]` | Fails: not the same constructor | Passes |
| `toHaveProperty` with a path that starts with a bracket (`'[0]'`) | Fails | Reads index `0` |
| `toContain(undefined)` on an array with a hole | Fails: `indexOf` skips holes | Passes |
| One `RegExp` with the `g` flag given to `toThrow` twice | Matches from index 0 both times | The second use starts at the `lastIndex` the first left, and fails |
| `.not.not` | Throws `TypeError: compact-test: .not.not is not supported` | Treats a repeated `.not` as one: `expect(1).not.not.toBe(2)` passes |
| Mock calls between tests | Cleared before each test, always | Cleared by the default `clearMocks: true`, which a config can turn off |
| End of a test body or hook | One event-loop turn after it settles: an immediate or a floating rejection it left is reported under it. An error from a 0 ms timer it left is reported under the test running when the timer fires, or on the file | Ends when it settles (not recorded) |
| Options object of a test or suite | `timeout` only; `fails`, `skip`, `retry` or any other key fails the file at load | Honoured |
| `globalSetup`, `setupFiles`, a config file | None. Compile fixture contracts before the run | Supported |
| `projects` | None: one root and one `[test]` table per run | Supported |
| `vi.mock` | Not hoisted; the factory runs at the call; async factories refused; a prior import refused | Hoisted; the factory runs at the first import |
| `vi.mock('pkg')`, then an import of another spelling of the same file (`pkg/index.js`) | The real module: only the exact specifier is replaced | The mock |
| `vi.mock` of a Node builtin (`node:fs`, `fs`) | Refused | Mocked |
| `vi.mock`: missing export, namespace, `require` | V8 link error or `undefined`; `[object Module]`; `ERR_REQUIRE_ESM` | `No "<name>" export is defined`; `[object Object]`; the real package |
| An object or array as a `$` title value | Shown whole, as `%s` shows it | Shortened: `{ …(1) }`, `[ 'xxxxxxxxxxxxxxxxxxxx', …(1) ]` (seen in vitest 5.1.1, not a recorded fixture) |
| `vi.spyOn(globalThis, 'fetch')` | The engine has no `fetch`: a spy with no original, whose calls return `undefined`. A restore deletes it again | Spies on Node's `fetch` |
| `vi.spyOn(object, key, 'get' \| 'set')` | Throws `compact-test: vi.spyOn with access type '<type>' is not supported` | Spies on the accessor |
| `vi.spyOn` of a getter that returns a function | The getter is replaced by a data property until restored | Keeps the getter and spies on what it returns (not a recorded fixture) |
| `vi.spyOn` of an ES module namespace export (`import * as ns`) | Throws `TypeError: Cannot redefine property: <name>` | Spies on it (recorded) |
| APIs not covered (`expect.objectContaining`, `it.concurrent`, `it.fails`, `.for`, `.extend`, tagged template `each`, `mockReturnValue`, ...) | Throw `compact-test: <name> is not supported` | Supported |
| `.only` inside `describe.skip` | `skipped`: there is no `pending` status | `pending` (recorded) |
| An unawaited failing `.rejects` in `afterEach` | The test fails with the assertion's error | The test fails "not awaited", plus an unhandled rejection (recorded) |
| An unawaited failing `.rejects` in `beforeAll` | The suite fails; its tests are `skipped` | Tests pass, plus an unhandled rejection (recorded) |
| Value display | 6 levels, then `[Object]`/`[Array]`; no truncation; `BigInt64Array[ 1 ]` | Objects 4 levels, long values truncated; `BigInt64Array{ '0': 1n }` (recorded) |
| A missing import | The engine's message, with the absolute path | `Cannot find module './x.ts' imported from ...` (recorded) |
| `VITEST`, `NODE_ENV` | Not set | Set |
| `toStrictEqual` of `process.env` and a plain copy (`{ ...process.env }`) | Passes: `process.env` is a plain object | Fails: Node's `process.env` is an instance of an anonymous class. `toEqual` passes in both |
| Timers pending when the last hook ends | Work already due runs and its errors fail the file. Work that this work schedules, and a timer whose delay has still to pass, may or may not run before the file ends | The same kind of cut, at its own place (not recorded) |
| An unawaited `.resolves` or `.rejects` made by work that runs after the last hook | Made by work already due when the last hook ends: fails the file if it fails; one that passes fails as not awaited; one that never settles waits the hook timeout and fails. Made by work that this work schedules (an awaited assertion, then a 0 ms timer, then the unawaited one): may or may not be seen | One that fails left by a test fails the run; left by `afterAll`, it has been seen both ways. One that passes or never settles passes |
| `toMatchObject` with a symbol key whose values differ | Fails | Passes |
| `toStrictEqual` of two `ArrayBuffer`s with equal bytes and a different own key | Fails | Passes |
| `toEqual` of two object literals, each with its own `Symbol.iterator` method | Fails: the two methods differ | Passes |
| An async `describe` callback | Suite error | Allowed |
| The test context | Throws on any read | A context object |
| `process.on` listeners | Never run | Run |
| `Start at` | UTC | Local time |

## Limits

- Heap exhaustion: V8's fatal out-of-memory error kills the process (signal 5, exit
  133 on Linux). No report and no JSON file; every file's result is lost.
- Patching globals:
  - Replacing `Promise`, `Promise.resolve`, `Promise.reject`, `setTimeout`,
    `clearTimeout`, `Date.now`, `performance.now`, `Object.is`, `Object.keys`,
    `Symbol.for`, `console` or the runner's internal global changes no verdict.
  - Replacing a prototype method the runner calls is not guarded: `RegExp.prototype`,
    `Array.prototype`, `String.prototype`, `Promise.prototype.then`,
    `Function.prototype.call` and `apply`. After `RegExp.prototype.test = () => true`,
    a failing `toMatch` passes; after `String.prototype.includes = () => true`, a
    failing `toContain('x')` or `toMatch('x')` passes; after
    `String.prototype.indexOf = () => 0`, a failing `toThrow('other')` passes.
  - The runner's internals sit on `globalThis[Symbol.for('compact-test.internal')]`,
    readable by specs. It is not a security boundary.
  - A spec or its source importing `compact-test/internal/*` or
    `compact-simulate/internal/*`, or its `engine:` URL, fails: `Cannot find built-in
    module '<specifier> (runner modules only)'`.
- Work already due when a file's last hook ends runs, and its errors fail the file.
  Work that this work schedules, and a timer whose delay has still to pass, may or may
  not run before the file ends: what does not run reports nothing. An unawaited
  assertion such work makes may or may not be seen.
- `process.on('uncaughtException')` and `process.on('unhandledRejection')` listeners
  never run; the runner reports the error instead.
- `--json -` with stdout closed (`>&-`) loses the report and keeps the run's exit code.
  The Rust runtime opens `/dev/null` on a closed stdout before `main`, so the write
  succeeds, as with `>/dev/null`.
- Tests within a file run one at a time.
- The engine's own [limits](../compact-engine/README.md#limits-and-failures) apply.

## Used by

[`compact-simulate`](../compact-simulate) is built into this binary as
`@openzeppelin/compact-simulator` (see [the built-in simulator](#the-built-in-simulator)).
Its tests run the simulator package's specs through this crate's library. No package of
this repository runs its own tests on it yet.

## Open

- The 5 compact-contracts privacy specs (at `a33034cc`) fail to load:
  `node:diagnostics_channel.tracingChannel is not available`. Their shared helpers
  import the live-harness network stack at module top level, and the engine's
  `diagnostics_channel` is inert. Options: a lazy import in compact-contracts, a larger
  Node layer in the engine, or staying on vitest.
- `tsconfig`: the engine keeps define semantics for class fields, which matches vitest
  only for a `target` of ES2022 or later. No setting is read.
- Four TypeScript shapes vitest loads and the engine refuses: `export =`,
  `import x = require()`, an extensionless relative import, and a JSON import without
  `with { type: 'json' }`. Rewrite them in specs, or have the runner transform them.
- Projects: named groups of files with their own settings, as vitest's `--project`.
- Parallelism beyond files: tests within one file, as `.concurrent`.

## Tests

```sh
npm ci --ignore-scripts --prefix crates/compact-engine/tests/fixtures/pin-0.23
cargo test -p compact-test
```

- From the repo root. The suite runs spec fixtures through the library and the binary,
  with every host input pinned: env, `CI`, jobs, colour and temp directory.
- `a_compiled_contract_spec_runs_without_yarn` drives the engine's compiled Counter
  fixture, and `tests/simulator.rs` links its temp projects' `node_modules` to the same
  install, so both need `pin-0.23`. CI runs them.
- [`tests/fixtures/recorded`](tests/fixtures/recorded/README.md) holds vitest 5.1.1's
  verdicts for the matcher, lifecycle, error and mock fixtures, with the command that
  recorded them.

## Exit test

The [simulator package's](../../packages/simulator) 20 spec files pass under
`compact-test`, still on the TypeScript simulator.

This is a local check, not run in CI: CI has no yarn and no Compact toolchain. From
`packages/simulator`, with its dependencies installed and its six fixture contracts
compiled by `compact-compiler`, `MIDNIGHT_BACKEND=dry compact-test`:

- runs 20 files and 225 tests, all passing, exit 0, no unhandled error;
- gives, per file and in order, the test names and statuses vitest 5.1.1 gives, once
  the 10 `SampleZOwnable` titles that carry `Math.random()` values are normalised;
- gives the same test statuses as vitest for 15 broken copies: flipped matchers, hook
  throws, an unhandled rejection, a throwing timer, an unawaited `.rejects`, an empty
  `describe` and a missing artifact.

The same specs on the built-in simulator, and the compact-contracts unit specs, are
[`compact-simulate`'s exit test](../compact-simulate/README.md#exit-test).
