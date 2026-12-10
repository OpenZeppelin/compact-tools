import { it } from 'vitest';

setTimeout(() => {
  throw new Error('timer');
}, 0);

it('passes', () => {});
