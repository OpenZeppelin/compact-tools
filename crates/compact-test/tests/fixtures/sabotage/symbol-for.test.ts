import { expect, it } from 'vitest';

Symbol.for = (key: string) => Symbol(key);

it('fails a matcher', () => {
  expect(1).toBe(2);
});

it('passes', () => {
  expect(1).toBe(1);
});
