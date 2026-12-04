import { expect, it } from 'vitest';

Promise.reject(new Error('top-level rejection'));

it('still runs', () => {
  expect(1).toBe(1);
});
