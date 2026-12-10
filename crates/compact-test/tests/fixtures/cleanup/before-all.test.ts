import { beforeAll, describe, expect, it } from 'vitest';

describe('suite', () => {
  beforeAll(() => () => {
    throw new Error('cleanup of beforeAll failed');
  });

  it('passes', () => {
    expect(1).toBe(1);
  });
});
