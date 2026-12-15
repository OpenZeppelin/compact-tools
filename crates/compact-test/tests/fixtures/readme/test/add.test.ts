import { describe, expect, it } from 'vitest';

const add = (a: number, b: number): number => a + b;

describe('add', () => {
  it('adds two numbers', () => {
    expect(add(1, 2)).toBe(3);
  });

  it.each([
    [0, 0, 0],
    [-1, 1, 0],
  ])('add(%i, %i) is %i', (a, b, sum) => {
    expect(add(a, b)).toBe(sum);
  });

  it.todo('adds bigints');
});
