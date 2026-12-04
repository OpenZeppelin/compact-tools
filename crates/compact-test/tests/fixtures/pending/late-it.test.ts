import { it } from 'vitest';

setTimeout(() => {
  it('late', () => {
    throw new Error('late');
  });
}, 0);

it('passes', () => {});
