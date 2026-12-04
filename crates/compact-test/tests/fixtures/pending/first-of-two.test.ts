import { it } from 'vitest';

it('leaves a throwing 0 ms timer', () => {
  setTimeout(() => {
    throw new Error('timer');
  }, 0);
});

it('passes after it', () => {});
