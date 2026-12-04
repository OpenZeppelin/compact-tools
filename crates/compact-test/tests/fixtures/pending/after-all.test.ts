import { afterAll, it } from 'vitest';

afterAll(() => {
  setTimeout(() => {
    throw new Error('timer');
  }, 0);
});

it('passes', () => {});
