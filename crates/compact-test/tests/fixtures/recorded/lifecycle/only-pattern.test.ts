import { expect, it } from 'vitest';

it.only('chosen by only', () => {
  expect(1).toBe(1);
});

it('picked by the pattern', () => {
  expect(1).toBe(1);
});
