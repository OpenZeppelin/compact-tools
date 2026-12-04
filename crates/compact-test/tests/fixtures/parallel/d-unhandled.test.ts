import { it } from 'vitest';

it('leaves a rejection floating', () => {
  Promise.reject(new Error('floating'));
});
