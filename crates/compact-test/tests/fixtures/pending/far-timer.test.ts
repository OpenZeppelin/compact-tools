import { it } from 'vitest';

it('leaves a throwing 60 s timer', () => {
  setTimeout(() => {
    throw new Error('timer');
  }, 60_000);
});
