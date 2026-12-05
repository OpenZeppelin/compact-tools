import { it } from 'vitest';

it('leaves a rejection floating as the last test', () => {
  Promise.reject(new Error('late'));
});
