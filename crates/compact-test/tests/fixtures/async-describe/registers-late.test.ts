import { describe, expect, it } from 'vitest';

describe('async suite', async () => {
  await null;
  it('registered after an await', () => {
    expect(1).toBe(2);
  });
});

it('top level passes', () => {
  expect(1).toBe(1);
});
