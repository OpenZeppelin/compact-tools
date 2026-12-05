import { expect, it } from 'vitest';

(globalThis as unknown as Record<string, unknown>).console = undefined;

it('fails a matcher', () => {
  expect(1).toBe(2);
});

it('passes', () => {
  expect(1).toBe(1);
});
