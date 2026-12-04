# TypeScript fixtures

TypeScript the `tests/typescript.rs` tests load, with the project root set to this
directory. vitest is the reference for TypeScript semantics.

| File | Used for |
|---|---|
| `values.ts` | strip-only rows: class fields, generic calls, `satisfies`, `as const`, `import type` |
| `transformed.ts` | Transform rows: enum, namespace, parameter property, class fields and their initialiser order |
| `shapes.ts` | a type-only module |
| `values.test.ts` | prints each row under vitest; never run by the engine |
| `vitest.out` | the rows as vitest prints them |
| `throws.ts` | `.ts` line and column of a throw, in sync code and after an `await` |
| `elision.ts` | a type-only name imported without `type`: vitest elides it, the engine fails at link |
| `elision-transformed.ts` | the same import in a file the Transform pass handles |
| `example.ts` | the crate README's TypeScript example, verbatim |

## Bless `vitest.out`

`vitest.out` must come from vitest, never from the engine. Recorded with Node 24.15.0,
vitest 5.0.1 and `@tsconfig/node24` 24.0.6. In a scratch directory outside the repo:

```sh
cp crates/compact-engine/tests/fixtures/typescript/{package.json,*.ts} <scratch>/
cd <scratch>
echo '{ "extends": "@tsconfig/node24/tsconfig.json", "compilerOptions": { "isolatedModules": true } }' > tsconfig.json
npm install --no-save vitest@5.0.1 @tsconfig/node24@24.0.6
npx vitest run --disable-console-intercept | grep '^{"row"' > vitest.out
```

Then copy `vitest.out` back into this directory.
