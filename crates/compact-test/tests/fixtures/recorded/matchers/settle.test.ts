import { describe, expect, it } from 'vitest';

let called = false;

describe('resolves', () => {
  it('on a plain value', async () => {
    // @ts-expect-error not a promise
    await expect(1).resolves.toBe(1);
  });

  it('on a function returning a promise', async () => {
    await expect(() => {
      called = true;
      return Promise.resolve(1);
    }).resolves.toBe(1);
  });

  it('never calls the function', () => {
    expect(called).toBe(false);
  });
});

describe('rejects', () => {
  it('on a plain value', async () => {
    // @ts-expect-error not a promise
    await expect(1).rejects.toBe(1);
  });

  it('on a function returning a rejected promise', async () => {
    await expect(() => Promise.reject(new Error('r'))).rejects.toThrow('r');
  });

  it('on a function returning a plain value', async () => {
    await expect(() => 1).rejects.toBe(1);
  });

  it('on a function that throws at once', async () => {
    await expect(() => {
      throw new Error('sync');
    }).rejects.toThrow('sync');
  });
});
