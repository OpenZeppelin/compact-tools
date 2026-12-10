import { describe, expect, it } from 'vitest';

describe('passing', () => {
  it('compares with Object.is', () => {
    expect(1).toBe(1);
    expect(Number.NaN).toBe(Number.NaN);
    expect(0).not.toBe(-0);
  });

  it('awaits an async body', async () => {
    const value = await Promise.resolve('done');
    expect(value).toBe('done');
  });
});
