import { expect, it } from 'vitest';

expect(Promise.reject(new Error('a'))).rejects.toThrow('zzz');

it('passes', () => {
  expect(1).toBe(1);
});
