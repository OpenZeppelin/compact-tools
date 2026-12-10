import { afterAll, expect, it } from 'vitest';

afterAll(() => {
  setTimeout(() => {
    expect(Promise.reject(new Error('a'))).rejects.toThrow('zzz');
  }, 0);
});

it('passes', () => {});
