import { describe, it } from 'vitest';

const x = (count: number) => 'x'.repeat(count);

describe('long $ values', () => {
  it.each([
    { name: x(39) },
    { name: x(40) },
    { name: x(41) },
    { name: x(60) },
    { name: `${x(38)}😀${x(5)}` },
    { name: `${x(39)}😀${x(5)}` },
    { name: `${x(37)}é${x(5)}` },
    { name: 12345678901234567890123456789012345678901234567890 },
    { name: 123456789012345678901234567890123456789012345678901234567890n },
    { name: null },
  ])('$name', () => {});

  it.each([{ a: { b: x(50) } }])('nested $a.b', () => {});
  it.each([{ name: x(50), other: x(45) }])('two $name and $other', () => {});
  it.each([[x(50)]])('percent-s %s', () => {});
  it.each([[x(50), 'y']])('indexed $1 and $0', () => {});

  describe.each([{ name: x(50) }])('describe $name', () => {
    it('inner', () => {});
  });
});
