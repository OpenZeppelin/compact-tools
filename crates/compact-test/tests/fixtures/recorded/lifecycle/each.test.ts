import { describe, expect, it } from 'vitest';

class K {
  v = 1;
}

const noop = () => {};

describe('each', () => {
  it.each([
    'a',
    -0,
    Number.NaN,
    1n,
    { a: 1 },
    new K(),
    new Uint8Array([1, 2]),
    null,
    undefined,
    true,
  ])('%s', noop);

  it.each([
    [1, 1],
    [2.5, 2.5],
    [-0, -0],
    [1n, 1n],
    ['str', 'str'],
    [null, null],
    [true, true],
  ])('d %d i %i', noop);

  it.each([1, 2.5, -0, 1n, 'str'])('f %f', noop);
  it.each([{ a: 1 }])('j %j', noop);
  it.each(['str', 1])('o %o', noop);
  it.each(['x', 'y'])('%# %$ %s', noop);

  it.each([{ label: 'L', counter: 5n, deep: { x: 'D' }, list: [1, 'a'] }])(
    '$label $counter $deep $list $deep.x $missing $$v',
    noop,
  );

  it.each([
    [1, 2],
    [3, 4],
  ])('%s + %s', (a, b) => {
    expect(a + 1).toBe(b);
  });

  it.each([
    [1, 3],
    [3, 4],
  ])('row %s %s fails once', (a, b) => {
    expect(a + 1).toBe(b);
  });

  it.each(['one'])('only %s %s', noop);
  it.each([])('never registered', noop);
});

describe.each([['A'], ['B']])('suite %s', (name) => {
  it(`in ${name}`, noop);
});
