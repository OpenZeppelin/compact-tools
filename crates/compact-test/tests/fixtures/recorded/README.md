# Recorded vitest verdicts

Each `<group>/<case>.expected.json` holds what vitest 5.1.1 reported for one run of
specs in `<group>/`. The tests in `tests/{matchers,api,errors,mock}.rs` run the same
specs through compact-test and compare.

## Shape

```json
{ "rc": 1, "unhandled": 0, "files": [{ "file": "a.test.ts", "status": "failed",
  "message": null, "tests": [{ "name": "suite > title", "status": "failed",
  "message": "AssertionError: expected 1 to be 2 // Object.is equality" }] }] }
```

- `file`: relative to `<group>/`. Files sorted by byte order of that path.
- `name`: ancestor titles and the title joined with `" > "`.
- `status`: vitest's JSON status. `pending` is a `.only` test that never ran.
- `message`: the first line of the first failure message, or the file's load error.
- `unhandled`: the `Errors  N errors` line of the default reporter.
- `"*"`: the message is not compared (table below). Statuses are always compared.
- No absolute paths and no durations.

## Record

vitest 5.1.1 from this repo's `yarn.lock` (`corepack yarn install` at the root), Node
24.15.0. Each case ran twice with identical output. From `<group>/`, with `CI` unset
(or `CI=true` where the table says so) and `NO_COLOR=1`:

```sh
node <repo>/node_modules/vitest/vitest.mjs run --config <config> --root . \
  --reporter=json --outputFile=<out.json> --reporter=default <args> <filter>
```

`<config>` sets `environment: 'node'`, `include: ['**/*.{test,spec}.{ts,mts,js,mjs}']`,
`exclude: ['**/node_modules/**']`, `pool: 'forks'` and a `cacheDir` outside the repo.
`<out.json>` and the default reporter's text are reduced to the shape above.

| Case | Group | Filter | Args |
|---|---|---|---|
| `matchers` | `matchers` | `matchers.test.ts` | |
| `kinds` | `matchers` | `kinds.test.ts` | |
| `shapes` | `matchers` | `shapes.test.ts` | |
| `settle` | `matchers` | `settle.test.ts` | |
| `hooks-order` | `lifecycle` | `hooks-order.test.ts` | |
| `hook-throws` | `lifecycle` | `hook-throws.test.ts` | |
| `modifiers` | `lifecycle` | `modifiers.test.ts` | |
| `combos` | `lifecycle` | `combos.test.ts` | |
| `combos-pattern` | `lifecycle` | `combos-pattern.test.ts` | `-t match` |
| `each` | `lifecycle` | `each.test.ts` | |
| `long-titles` | `lifecycle` | `long-titles.test.ts` | |
| `long-titles-pattern` | `lifecycle` | `long-titles.test.ts` | `-t 'x… and'` |
| `all-skipped` | `lifecycle` | `all-skipped.test.ts` | |
| `describe-todo` | `lifecycle` | `describe-todo.test.ts` | |
| `no-rows` | `lifecycle` | `no-rows.test.ts` | |
| `tracked-hooks` | `lifecycle` | `tracked-hooks.test.ts` | |
| `timeouts` | `lifecycle` | `timeouts.test.ts` | `--testTimeout=40` |
| `filter` | `lifecycle` | `filter.test.ts` | `-t 'inner > leaf one'` |
| `filter-none` | `lifecycle` | `filter.test.ts` | `-t 'no such name'` |
| `empty-beside-skipped`, `empty-at-root`, `empty-only-elsewhere`, `empty-under-skip`, `empty-only-root`, `empty-only-nested`, `empty-only-suite`, `empty-own-skip` | `lifecycle` | `<case>.test.ts` | |
| `empty-beside-filtered` | `lifecycle` | `empty-beside-filtered.test.ts` | `-t chosen` |
| `only` | `lifecycle` | `only/` | |
| `only-ci` | `lifecycle` | `only/` | `CI=true` |
| `only-ci-pattern` | `lifecycle` | `only-pattern.test.ts` | `CI=true`, `-t picked` |
| `stray-only` | `lifecycle` | `stray-only.test.ts` | |
| `stray-only-ci` | `lifecycle` | `stray-only.test.ts` | `CI=true` |
| `only-chains` | `lifecycle` | `only-chains.test.ts` | |
| `only-chains-ci` | `lifecycle` | `only-chains.test.ts` | `CI=true` |
| `lazy` | `mock` | `lazy.test.ts` | |
| `called` | `mock` | `called.test.ts` | |
| `spy` | `mock` | `spy.test.ts` | |
| `spy-namespace` | `mock` | `spy-namespace.test.ts` | |
| `spy-edges` | `mock` | `spy-edges.test.ts` | |
| `timer`, `last`, `top-level`, `load-throw`, `missing-import`, `empty`, `bigint-title`, `unawaited-rejects`, `late-rejection`, `no-tests-describe` | `errors` | `<case>.test.ts` | |

## Messages not compared

| Case | Test or file | Why |
|---|---|---|
| `matchers` | `matchers > unknown matcher` | compact-test names the unsupported matcher |
| `kinds` | 15 `argument kinds` and `not with a wrong kind` rows | a wrong argument kind throws compact-test's own `TypeError` |
| `kinds` | `display > toEqual BigInt64Array` | vitest shows a bigint typed array as a keyed object |
| `kinds` | `display > toBe nested arrays`, `display > toBe deeply nested objects` | compact-test shows 6 levels, then `[Array]` or `[Object]` |
| `shapes` | 34 failing rows: extra array keys, `URL`, `AggregateError`, generators, the `Set` rows, buffers, own error fields, the `classes` rows | vitest displays these values otherwise: more keys, an empty string for a buffer or a generator, a `Set` as an array, `Promise{…}`, a `Symbol.toStringTag` in place of the class name, a `TextEncoder` as `{ encoding: 'utf-8' }` |
| `only-ci` | `file with only > focused` | compact-test names itself and has no `--allowOnly` |
| `only-ci-pattern` | `chosen by only` | compact-test names itself and has no `--allowOnly` |
| `stray-only` | `suite > placeholder`, `todo chain > only.todo` | compact-test has no `setFn` to name |
| `stray-only-ci`, `only-chains-ci` | every failing `.only` test | compact-test names itself and has no `--allowOnly` |
| `missing-import` | the file | the engine's resolution error names the absolute path |

`shapes` also pins two passes that look lenient and match vitest: `toEqual` of two
`ArrayBuffer`s, or two `DataView`s, with different bytes. Only `toStrictEqual` compares
bytes.

## Deliberate differences

Asserted as compact-test's behaviour in the Rust tests, with vitest's verdict kept here.

| Case | Where | vitest | compact-test |
|---|---|---|---|
| every case | a file whose only failure is an unhandled error | `passed` | `failed` |
| `kinds` | `toMatch(5)`, `toHaveLength('1')`, `toHaveProperty(1)` | pass | a wrong argument kind throws |
| `combos` | `.only` inside `describe.skip` | `pending` | `skipped` |
| `tracked-hooks` | unawaited failing assertion in `afterEach` | test fails "not awaited", plus an unhandled rejection | test fails with the assertion's error |
| `tracked-hooks` | unawaited failing assertion in `beforeAll` | tests pass, plus an unhandled rejection | the suite fails, its tests are skipped |
| `filter-none` | a name pattern that selects no test | rc 0 | rc 1 |
| `spy-namespace` | `vi.spyOn` on an ES module namespace export | spies on it | V8's `TypeError: Cannot redefine property` |
| `only-ci-pattern` | a `.only` failed under CI, the pattern selecting no other test | rc 0 | rc 1 |
| `only-chains-ci` | a test inside a `describe.only` under CI | `skipped`, the suite fails | `failed` |
