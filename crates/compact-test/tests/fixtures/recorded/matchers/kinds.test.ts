import { describe, expect, it, vi } from 'vitest';

const raise = (value: unknown): never => {
  throw value;
};
const boom = () => raise(new Error('boom xyz'));
const rejectErr = () => Promise.reject(new Error('rejected boom'));
/** Passes a value of the wrong kind past the type checker. */
const wrong = (value: unknown): never => value as never;

describe('argument kinds', () => {
  it('toThrow number arg', () => {
    expect(boom).toThrow(wrong(5));
  });
  it('toThrow null arg', () => {
    expect(boom).toThrow(wrong(null));
  });
  it('toThrow plain object arg', () => {
    expect(boom).toThrow(wrong({ message: 'boom xyz' }));
  });
  it('toMatch number expected', () => {
    expect('5').toMatch(wrong(5));
  });
  it('toHaveLength string expected', () => {
    expect([1]).toHaveLength(wrong('1'));
  });
  it('toHaveLength on null', () => {
    expect(null).toHaveLength(0);
  });
  it('toHaveLength on undefined', () => {
    expect(undefined).toHaveLength(0);
  });
  it('toHaveProperty on undefined', () => {
    expect(undefined).toHaveProperty('a');
  });
  it('toHaveProperty number path', () => {
    expect({ 1: 'a' }).toHaveProperty(wrong(1));
  });
  it('toContain plain object', () => {
    expect({ a: 1 }).toContain(wrong('a'));
  });
  it('toContain null', () => {
    expect(null).toContain(1);
  });
  it('toContain number actual', () => {
    expect(5).toContain(5);
  });
  it('expect.any undefined', () => {
    expect(1).toEqual(expect.any(wrong(undefined)));
  });
  it('expect.any string', () => {
    expect(1).toEqual(expect.any(wrong('Number')));
  });
  it('toBeTypeOf number arg', () => {
    expect(1).toBeTypeOf(wrong(5));
  });
  it('toMatchObject number expected', () => {
    expect({ a: 1 }).toMatchObject(wrong(5));
  });
  it('toMatchObject null expected', () => {
    expect({ a: 1 }).toMatchObject(wrong(null));
  });
  it('toMatchObject non-empty expected on number', () => {
    expect(5).toMatchObject({ a: 1 });
  });
  it('toHaveBeenCalledTimes string', () => {
    expect(vi.fn()).toHaveBeenCalledTimes(wrong('0'));
  });
  it('toHaveBeenCalledTimes on non-mock', () => {
    expect(() => 1).toHaveBeenCalledTimes(0);
  });
  it('toBeGreaterThan string expected', () => {
    expect(1).toBeGreaterThan(wrong('0'));
  });
  it('toBeLessThan string expected', () => {
    expect(1).toBeLessThan(wrong('2'));
  });
});

describe('not with a wrong kind', () => {
  it('not.toThrow non-function', () => {
    expect(5).not.toThrow();
  });
  it('not.toBeInstanceOf non-constructor', () => {
    expect({}).not.toBeInstanceOf(wrong({}));
  });
  it('not.toHaveBeenCalledWith on non-mock', () => {
    expect(() => 1).not.toHaveBeenCalledWith(1);
  });
  it('not.toHaveBeenCalledTimes on non-mock', () => {
    expect(() => 1).not.toHaveBeenCalledTimes(1);
  });
  it('not.toBeGreaterThan string actual', () => {
    expect(wrong('a')).not.toBeGreaterThan(1);
  });
  it('not.toMatch non-string actual', () => {
    expect(5).not.toMatch(/x/);
  });
  it('not.toHaveProperty on null', () => {
    expect(null).not.toHaveProperty('a');
  });
  it('not.toHaveLength no length', () => {
    expect({}).not.toHaveLength(1);
  });
  it('not.toContain null', () => {
    expect(null).not.toContain(1);
  });
  it('not.toEqual with a throwing ownKeys trap', () => {
    const trap = new Proxy(
      {},
      {
        ownKeys() {
          throw new Error('trap');
        },
      },
    );
    expect(trap).not.toEqual({ a: 1 });
  });
});

describe('not verdicts', () => {
  it('not.toContain string present', () => {
    expect('hello').not.toContain('ell');
  });
  it('not.toMatch present', () => {
    expect('abc').not.toMatch(/b/);
  });
  it('not.toBeTypeOf same', () => {
    expect(1).not.toBeTypeOf('number');
  });
  it('not.toThrow matching string', () => {
    expect(boom).not.toThrow('boom');
  });
  it('not.toHaveProperty present', () => {
    expect({ a: 1 }).not.toHaveProperty('a');
  });
  it('not.toHaveLength same', () => {
    expect([1]).not.toHaveLength(1);
  });
  it('not.toBeInstanceOf same class', () => {
    expect(new Error('x')).not.toBeInstanceOf(Error);
  });
  it('not.toBeNull null', () => {
    expect(null).not.toBeNull();
  });
  it('not.toBeUndefined undefined', () => {
    expect(undefined).not.toBeUndefined();
  });
  it('not.toBeDefined defined', () => {
    expect(1).not.toBeDefined();
  });
  it('not.toBeGreaterThan greater', () => {
    expect(2).not.toBeGreaterThan(1);
  });
  it('not.toBeGreaterThanOrEqual equal', () => {
    expect(1).not.toBeGreaterThanOrEqual(1);
  });
  it('not.toBeLessThan less', () => {
    expect(1).not.toBeLessThan(2);
  });
  it('not.toBeLessThanOrEqual equal', () => {
    expect(1).not.toBeLessThanOrEqual(1);
  });
  it('not.toMatchObject subset', () => {
    expect({ a: 1, b: 2 }).not.toMatchObject({ a: 1 });
  });
  it('not.toHaveBeenCalledTimes same', () => {
    const f = vi.fn();
    f();
    expect(f).not.toHaveBeenCalledTimes(1);
  });
  it('not.toHaveBeenCalledWith called', () => {
    const f = vi.fn();
    f(1);
    expect(f).not.toHaveBeenCalledWith(1);
  });
  it('not.toStrictEqual same', () => {
    expect({ a: 1 }).not.toStrictEqual({ a: 1 });
  });
  it('rejects.not.toThrow matching', async () => {
    await expect(rejectErr()).rejects.not.toThrow('boom');
  });
  it('resolves.not.toBe same', async () => {
    await expect(Promise.resolve(7)).resolves.not.toBe(7);
  });
});

describe('equality', () => {
  it('self cycle vs two-node cycle', () => {
    const self: Record<string, unknown> = {};
    self.next = self;
    const first: Record<string, unknown> = {};
    const second: Record<string, unknown> = { next: first };
    first.next = second;
    expect(self).toEqual(first);
  });
  it('two-node cycles', () => {
    const a1: Record<string, unknown> = {};
    const a2: Record<string, unknown> = { next: a1 };
    a1.next = a2;
    const b1: Record<string, unknown> = {};
    const b2: Record<string, unknown> = { next: b1 };
    b1.next = b2;
    expect(a1).toEqual(b1);
  });
  it('toEqual [0] [-0]', () => {
    expect([0]).toEqual([-0]);
  });
  it('toEqual Map value 0 -0', () => {
    expect(new Map([[1, 0]])).toEqual(new Map([[1, -0]]));
  });
  it('toEqual Error cause differs', () => {
    const left = new Error('x', { cause: 1 });
    expect(left).toEqual(new Error('x', { cause: 2 }));
  });
  it('toEqual Error cause same', () => {
    const left = new Error('x', { cause: 1 });
    expect(left).toEqual(new Error('x', { cause: 1 }));
  });
  it('toStrictEqual Uint8Array vs Uint16Array', () => {
    expect(Uint8Array.of(1, 2)).toStrictEqual(Uint16Array.of(1, 2));
  });
  it('toStrictEqual Uint8Array vs array', () => {
    expect(Uint8Array.of(1, 2)).toStrictEqual([1, 2]);
  });
  it('toStrictEqual Uint8Array lengths differ', () => {
    expect(Uint8Array.of(1, 2)).toStrictEqual(Uint8Array.of(1, 2, 0));
  });
  it('toHaveProperty value -0', () => {
    expect({ a: 0 }).toHaveProperty('a', -0);
  });
  it('toEqual undefined vs missing in array element', () => {
    expect([{ a: 1, b: undefined }]).toEqual([{ a: 1 }]);
  });
});

describe('display', () => {
  it('toEqual boxed zero', () => {
    expect(Reflect.construct(Number, [0])).toEqual(1);
  });
  it('toEqual boxed string', () => {
    expect(Reflect.construct(String, ['s'])).toEqual('s');
  });
  it('toEqual boxed boolean', () => {
    expect(Reflect.construct(Boolean, [true])).toEqual(true);
  });
  it('toEqual Uint8Array with zero', () => {
    expect(Uint8Array.of(0)).toEqual(Uint8Array.of(1));
  });
  it('toEqual Float64Array with -0', () => {
    expect(Float64Array.of(-0)).toEqual(Float64Array.of(1));
  });
  it('toEqual BigInt64Array', () => {
    expect(BigInt64Array.of(1n)).toEqual(BigInt64Array.of(2n));
  });
  it('toBe null-prototype object', () => {
    expect(Object.create(null)).toBe(1);
  });
  it('toBe nested arrays', () => {
    expect([[[[[[[[1]]]]]]]]).toBe(1);
  });
  it('toBe deeply nested objects', () => {
    let nested: unknown = 1;
    for (let depth = 0; depth < 12; depth += 1) nested = { n: nested };
    expect(nested).toBe(1);
  });
});

describe('async forms', () => {
  it('rejects on a sync-throwing function', async () => {
    const sync = () => raise(new Error('sync'));
    await expect(sync).rejects.toThrow('sync');
  });
  it('then reads undefined', () => {
    const assertion = expect(1) as unknown as Record<string, unknown>;
    expect(assertion.then).toBeUndefined();
  });
  it('await expect settles', async () => {
    await expect(1);
  });
});
