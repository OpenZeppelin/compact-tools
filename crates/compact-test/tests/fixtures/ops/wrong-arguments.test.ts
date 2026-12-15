import { expect, it } from 'vitest';

type Op = (...args: unknown[]) => unknown;
const host = globalThis as unknown as Record<symbol, Record<string, Op>>;
const internal = host[Symbol.for('compact-test.internal')];
const huge = 'x'.repeat(10_000_000);

it.each([
  ['enter', [null, 'x', 5]],
  ['plan', [42]],
  ['plan', [{ tests: 'x', describes: -1 }]],
  ['result', [null]],
  ['result', [{ id: 'x', status: 7 }]],
  ['suiteError', [huge]],
  ['mock', [1, 2]],
])('%s refuses a wrong argument', (name, args) => {
  const op = internal[name as string];
  expect(() => op(...(args as unknown[]))).toThrow();
});

it('coerces the strings unhandled and diff take', () => {
  internal.unhandled(new Error('forged'), 5);
  expect(typeof internal.diff(null, {})).toBe('string');
});

it('passes after them', () => {
  expect(1).toBe(1);
});
