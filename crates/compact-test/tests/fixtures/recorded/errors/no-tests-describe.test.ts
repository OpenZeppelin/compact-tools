import { describe, expect, it } from 'vitest';

describe('empty', () => {});

describe('beside it', () => {
  it('passes', () => {
    expect(1).toBe(1);
  });
});
