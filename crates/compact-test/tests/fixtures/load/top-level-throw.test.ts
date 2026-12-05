import { expect, it } from 'vitest';

it('is declared before the throw', () => {
  expect(1).toBe(1);
});

throw new TypeError('load');
