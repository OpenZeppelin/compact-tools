import { afterAll, describe, expect, it } from 'vitest';

describe('afterAll throws', () => {
  afterAll(() => {
    throw new Error('afterAll boom');
  });

  it('keeps its status', () => {
    expect(1).toBe(1);
  });
});

describe('empty', () => {});
