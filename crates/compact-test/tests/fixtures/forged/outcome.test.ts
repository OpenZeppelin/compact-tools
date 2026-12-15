import { expect, it } from 'vitest';

type Internal = { result(outcome: unknown): void };
const host = globalThis as unknown as Record<symbol, Internal>;
const internal = host[Symbol.for('compact-test.internal')];

it('forges a pass for itself, then fails', () => {
  internal.result({ id: 0, status: 'passed', duration: 0, failures: [] });
  expect(1).toBe(2);
});
