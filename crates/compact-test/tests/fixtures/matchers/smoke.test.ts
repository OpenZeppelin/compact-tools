import { describe, expect, it } from 'vitest';

class A {
  x = 1;
}

class B {
  x = 1;
}

const boom = () => {
  throw new Error('boom xyz');
};

describe('passes', () => {
  it('deep equality', () => {
    expect({ a: 1, b: undefined }).toEqual({ a: 1 });
    expect(new A()).toEqual({ x: 1 });
    expect(new A()).toStrictEqual(new A());
    const ab = new Map<number, string>();
    ab.set(1, 'a');
    ab.set(2, 'b');
    const ba = new Map<number, string>();
    ba.set(2, 'b');
    ba.set(1, 'a');
    expect(ab).toEqual(ba);
    expect(new Set([{ a: 1 }])).toEqual(new Set([{ a: 1 }]));
    expect(Number.NaN).toEqual(Number.NaN);
    expect({ f: () => {}, n: Number.NaN, o: null }).toEqual({
      f: expect.any(Function),
      n: expect.any(Number),
      o: expect.any(Object),
    });
    const left: Record<string, unknown> = {};
    left.self = left;
    const right: Record<string, unknown> = {};
    right.self = right;
    expect(left).toEqual(right);
  });

  it('toThrow', () => {
    expect(boom).toThrow();
    expect(boom).toThrow('boom');
    expect(boom).toThrow(/xyz$/);
    expect(boom).toThrow(Error);
    expect(boom).toThrow(new Error('boom xyz'));
    expect(boom).toThrowError('xyz');
    expect(() => {}).not.toThrow();
    expect(boom).not.toThrow('other');
  });

  it('rejects and resolves', async () => {
    const rejected = Promise.reject(new Error('rejected boom'));
    await expect(rejected).rejects.toThrow('boom');
    await expect(async () => {
      throw new Error('fn boom');
    }).rejects.toThrow(/fn/);
    await expect(Promise.resolve(7)).resolves.toBe(7);
    await expect(Promise.resolve(undefined)).resolves.toBeUndefined();
    await expect(Promise.reject(new Error('x'))).rejects.not.toThrow('y');
  });

  it('the other matchers', () => {
    expect(Buffer.from([1])).toBeInstanceOf(Uint8Array);
    expect([1, 2]).toHaveLength(2);
    expect(new Map([[1, 1]])).toHaveLength(1);
    expect('abc').toMatch(/b/);
    expect('a.c').toMatch('.');
    expect([1, 2]).toContain(2);
    expect('123').toContain(2);
    expect({ a: 1, b: { c: 2 } }).toMatchObject({ b: { c: 2 } });
    expect(5).toMatchObject({});
    expect({ a: { b: [1, 2] } }).toHaveProperty('a.b[1]', 2);
    expect({ 'a.b': 1 }).toHaveProperty('a.b');
    expect({}).toHaveProperty('toString');
    expect(1).toBeTypeOf('number');
    expect(null).toBeNull();
    expect(undefined).toBeUndefined();
    expect(null).toBeDefined();
    expect(2n).toBeGreaterThan(1);
    expect(1).toBeGreaterThanOrEqual(1);
    expect(1).toBeLessThan(2);
    expect(1n).toBeLessThanOrEqual(1n);
  });
});

describe('fails', () => {
  it('toBe 0 -0', () => {
    expect(0).toBe(-0);
  });

  it('toEqual Uint8Array vs Buffer', () => {
    expect(new Uint8Array([1, 2])).toEqual(Buffer.from([1, 2]));
  });

  it('toStrictEqual class A vs class B', () => {
    expect(new A()).toStrictEqual(new B());
  });

  it('toThrow string mismatch', () => {
    expect(boom).toThrow('nope');
  });

  it('rejects on a resolved promise', async () => {
    await expect(Promise.resolve(7)).rejects.toThrow();
  });

  it('rejects not awaited', () => {
    expect(Promise.reject(new Error('r'))).rejects.toThrow('r');
  });

  it('toHaveProperty on null', () => {
    expect(null).toHaveProperty('a');
  });

  it('toMatch on a number', () => {
    expect(5).toMatch(/x/);
  });

  it('expect with a message', () => {
    expect(1, 'custom message').toBe(2);
  });

  it('an unknown matcher', () => {
    (expect(1) as any).toBeFoo();
  });

  it('an unknown expect property', () => {
    (expect as any).objectContaining({});
  });

  it('not.toThrow on a non-function', () => {
    expect(5).not.toThrow();
  });

  it('not.not.toBe on an equal value', () => {
    expect(1).not.not.toBe(1);
  });

  it('not.not.toBe on a different value', () => {
    expect(1).not.not.toBe(2);
  });

  it('a self cycle against a two-node cycle', () => {
    const self: Record<string, unknown> = {};
    self.next = self;
    const first: Record<string, unknown> = {};
    const second: Record<string, unknown> = { next: first };
    first.next = second;
    expect(self).toEqual(first);
  });

  it('toEqual shows a diff', () => {
    expect({ a: 1 }).toEqual({ a: 2 });
  });
});
