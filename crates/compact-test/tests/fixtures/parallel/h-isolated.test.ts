import { expect, it } from 'vitest';

it('never sees a global another file set', () => {
  expect((globalThis as Record<string, unknown>).leak).toBe(undefined);
});
