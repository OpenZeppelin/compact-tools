import { expect, it } from 'vitest';

type Internal = {
  mock(specifier: unknown, value: object, names: string[]): void;
};

const key = Symbol.for('compact-test.internal');
const internal = (globalThis as unknown as Record<symbol, Internal>)[key];

const refused: unknown[] = [
  5,
  null,
  undefined,
  {},
  ['fake-pkg'],
  '',
  './backend/DryBackend.js',
  '../x.ts',
  '/x.ts',
  'file:///x.ts',
  'node:fs',
  'fs',
  'fs/promises',
  'engine:@openzeppelin/compact-simulator',
  'engine:compact-simulate/internal/index.ts',
  'engine-main:compact-test',
  'compact-test/internal/runner',
  'compact-simulate/internal/index.ts',
  'compact-simulate/internal/backend/DryBackend.ts',
];

for (const specifier of refused) {
  it(`refuses ${JSON.stringify(specifier) ?? 'undefined'}`, () => {
    internal.mock(specifier, { faked: true }, ['faked']);
  });
}

it('leaves fs real', async () => {
  const prefixed = await import('node:fs');
  const bare = await import('fs');
  expect(typeof prefixed.readFileSync).toBe('function');
  expect(typeof bare.readFileSync).toBe('function');
});
