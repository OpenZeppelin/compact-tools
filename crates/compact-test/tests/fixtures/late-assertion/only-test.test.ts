import { expect, it } from 'vitest';

it('leaves a 0 ms timer that makes a failing assertion', () => {
  setTimeout(() => {
    expect(Promise.reject(new Error('a'))).rejects.toThrow('zzz');
  }, 0);
});
