import { expect, it } from 'vitest';

const key = Symbol.for('compact-test.internal');
const host = globalThis as unknown as Record<symbol, unknown>;

it('cannot replace the internal global', () => {
  host[key] = {};
});

it('cannot delete the internal global', () => {
  delete host[key];
});

it('fails a matcher after them', () => {
  expect(1).toBe(2);
});

it('passes after them', () => {
  expect(1).toBe(1);
});
