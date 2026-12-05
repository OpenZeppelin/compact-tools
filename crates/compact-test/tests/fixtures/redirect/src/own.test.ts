import { expect, it } from 'vitest';

it('a spec under the redirect directory loads from disk', () => {
  expect(import.meta.url.startsWith('file:')).toBe(true);
});
