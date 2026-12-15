import { afterEach, it } from 'vitest';

afterEach(() => {
  setTimeout(() => {
    throw new Error('timer');
  }, 0);
});

it('passes', () => {});
