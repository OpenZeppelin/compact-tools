import { it } from 'vitest';

it('sets a global', () => {
  (globalThis as Record<string, unknown>).leak = 1;
});
