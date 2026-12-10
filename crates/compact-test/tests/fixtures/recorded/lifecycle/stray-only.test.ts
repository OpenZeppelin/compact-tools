import { describe, expect, it } from 'vitest';

describe('suite', () => {
  it.only('placeholder');
  it('real check', () => {
    expect(1).toBe(2);
  });
});

describe('todo chain', () => {
  it.only.todo('only.todo');
});
