import { describe, expect, it, vi } from 'vitest';

class A {
  x = 1;
}

class B {
  x = 1;
}

class WithGetter {
  _v = 2;
  get g() {
    return this._v;
  }
}

const raise = (value: unknown): never => {
  throw value;
};
const boom = () => raise(new Error('boom xyz'));
const throwsType = () => raise(new TypeError('bad type'));
const throwsString = () => raise('plain string');
const throwsObj = () => raise({ message: 'obj message' });
const noThrow = () => 42;
const rejectErr = () => Promise.reject(new Error('rejected boom'));
const rejectStr = () => Promise.reject('rejected string');
const resolveVal = () => Promise.resolve(7);

const sparse = (): number[] => {
  const array: number[] = [];
  array[0] = 1;
  array[2] = 3;
  return array;
};

describe('matchers', () => {
  it('toBe 1 1', () => {
    expect(1).toBe(1);
  });
  it('toBe NaN NaN', () => {
    expect(Number.NaN).toBe(Number.NaN);
  });
  it('toBe 0 -0', () => {
    expect(0).toBe(-0);
  });
  it('toBe {} {}', () => {
    expect({}).toBe({});
  });
  it('toBe 1n 1n', () => {
    expect(1n).toBe(1n);
  });
  it('toBe 1n 1', () => {
    expect(1n).toBe(1 as unknown as bigint);
  });
  it('toBe same ref', () => {
    const o = {};
    expect(o).toBe(o);
  });
  it('toBe "a" "a"', () => {
    expect('a').toBe('a');
  });
  it('not.toBe 1 2', () => {
    expect(1).not.toBe(2);
  });
  it('not.toBe 1 1', () => {
    expect(1).not.toBe(1);
  });

  it('toEqual undefined key', () => {
    expect({ a: 1, b: undefined }).toEqual({ a: 1 });
  });
  it('toStrictEqual undefined key', () => {
    expect({ a: 1, b: undefined }).toStrictEqual({ a: 1 });
  });
  it('toEqual sparse vs undefined', () => {
    expect(sparse()).toEqual([1, undefined, 3]);
  });
  it('toStrictEqual sparse vs undefined', () => {
    expect(sparse()).toStrictEqual([1, undefined, 3]);
  });
  it('toEqual [undefined] vs []', () => {
    expect([undefined]).toEqual([]);
  });
  it('toEqual class vs plain', () => {
    expect(new A()).toEqual({ x: 1 });
  });
  it('toStrictEqual class vs plain', () => {
    expect(new A()).toStrictEqual({ x: 1 });
  });
  it('toEqual class A vs class B', () => {
    expect(new A()).toEqual(new B());
  });
  it('toStrictEqual class A vs class B', () => {
    expect(new A()).toStrictEqual(new B());
  });
  it('toStrictEqual class A vs class A', () => {
    expect(new A()).toStrictEqual(new A());
  });
  it('toEqual Uint8Array same', () => {
    expect(Uint8Array.of(1, 2)).toEqual(Uint8Array.of(1, 2));
  });
  it('toEqual Uint8Array differ', () => {
    expect(Uint8Array.of(1, 2)).toEqual(Uint8Array.of(1, 3));
  });
  it('toStrictEqual Uint8Array same', () => {
    expect(Uint8Array.of(1, 2)).toStrictEqual(Uint8Array.of(1, 2));
  });
  it('toEqual Uint8Array vs Buffer', () => {
    expect(Uint8Array.of(1, 2)).toEqual(Buffer.from([1, 2]));
  });
  it('toStrictEqual Uint8Array vs Buffer', () => {
    expect(Uint8Array.of(1, 2)).toStrictEqual(Buffer.from([1, 2]));
  });
  it('toEqual Uint8Array vs array', () => {
    expect(Uint8Array.of(1, 2)).toEqual([1, 2]);
  });
  it('toEqual Uint8Array vs Uint16Array', () => {
    expect(Uint8Array.of(1, 2)).toEqual(Uint16Array.of(1, 2));
  });
  it('toEqual Uint8Array lengths differ', () => {
    expect(Uint8Array.of(1, 2)).toEqual(Uint8Array.of(1, 2, 0));
  });
  it('toEqual 1n 1n', () => {
    expect(1n).toEqual(1n);
  });
  it('toEqual 1n 1', () => {
    expect(1n).toEqual(1);
  });
  it('toEqual {v:1n} {v:1n}', () => {
    expect({ v: 1n }).toEqual({ v: 1n });
  });
  it('toEqual Map same', () => {
    expect(new Map([[1, { a: 1 }]])).toEqual(new Map([[1, { a: 1 }]]));
  });
  it('toEqual Map other order', () => {
    const ab = new Map<number, string>();
    ab.set(1, 'a');
    ab.set(2, 'b');
    const ba = new Map<number, string>();
    ba.set(2, 'b');
    ba.set(1, 'a');
    expect(ab).toEqual(ba);
  });
  it('toEqual Map differ', () => {
    expect(new Map([[1, 'a']])).toEqual(new Map([[1, 'b']]));
  });
  it('toEqual Map object keys deep', () => {
    expect(new Map([[{ k: 1 }, 'a']])).toEqual(new Map([[{ k: 1 }, 'a']]));
  });
  it('toEqual Set same other order', () => {
    expect(new Set([1, 2])).toEqual(new Set([2, 1]));
  });
  it('toEqual Set deep members', () => {
    expect(new Set([{ a: 1 }])).toEqual(new Set([{ a: 1 }]));
  });
  it('toEqual Set differ', () => {
    expect(new Set([1])).toEqual(new Set([2]));
  });
  it('toEqual NaN NaN', () => {
    expect(Number.NaN).toEqual(Number.NaN);
  });
  it('toEqual 0 -0', () => {
    expect(0).toEqual(-0);
  });
  it('toStrictEqual 0 -0', () => {
    expect(0).toStrictEqual(-0);
  });
  it('toEqual {a:0} {a:-0}', () => {
    expect({ a: 0 }).toEqual({ a: -0 });
  });
  it('toEqual Error same message', () => {
    expect(new Error('x')).toEqual(new Error('x'));
  });
  it('toEqual Error differ message', () => {
    expect(new Error('x')).toEqual(new Error('y'));
  });
  it('toEqual Error vs TypeError same message', () => {
    expect(new Error('x')).toEqual(new TypeError('x'));
  });
  it('toEqual Date same', () => {
    expect(new Date(5)).toEqual(new Date(5));
  });
  it('toEqual Date differ', () => {
    expect(new Date(5)).toEqual(new Date(6));
  });
  it('toEqual non-enumerable ignored', () => {
    const o = {};
    Object.defineProperty(o, 'h', { value: 1, enumerable: false });
    expect(o).toEqual({});
  });
  it('toEqual getter own vs value', () => {
    expect(new WithGetter()).toEqual({ _v: 2 });
  });
  it('toEqual null-proto vs {}', () => {
    const bare = Object.assign(Object.create(null), { a: 1 });
    expect(bare).toEqual({ a: 1 });
  });
  it('toStrictEqual null-proto vs {}', () => {
    const bare = Object.assign(Object.create(null), { a: 1 });
    expect(bare).toStrictEqual({ a: 1 });
  });
  it('toEqual same fn', () => {
    const f = () => 1;
    expect({ f }).toEqual({ f });
  });
  it('toEqual different fns', () => {
    expect({ f: () => 1 }).toEqual({ f: () => 1 });
  });
  it('toEqual symbol key', () => {
    const s = Symbol('s');
    expect({ [s]: 1 }).toEqual({ [s]: 2 });
  });
  it('toEqual undefined vs null', () => {
    expect(undefined).toEqual(null);
  });
  it('toEqual array extra undefined prop', () => {
    expect([1, 2]).toEqual([1, 2, undefined]);
  });
  it('toEqual nested undefined', () => {
    expect({ a: { b: undefined, c: 1 } }).toEqual({ a: { c: 1 } });
  });
  it('toStrictEqual nested undefined', () => {
    expect({ a: { b: undefined, c: 1 } }).toStrictEqual({ a: { c: 1 } });
  });
  it('toEqual boxed vs primitive', () => {
    expect(Reflect.construct(Number, [1])).toEqual(1);
  });
  it('toEqual cyclic', () => {
    const a: Record<string, unknown> = {};
    a.self = a;
    const b: Record<string, unknown> = {};
    b.self = b;
    expect(a).toEqual(b);
  });
  it('not.toEqual differ', () => {
    expect({ a: 1 }).not.toEqual({ a: 2 });
  });
  it('not.toEqual same', () => {
    expect({ a: 1 }).not.toEqual({ a: 1 });
  });
  it('not.toStrictEqual undefined key', () => {
    expect({ a: 1, b: undefined }).not.toStrictEqual({ a: 1 });
  });
  it('toEqual expect.any(Function)', () => {
    expect({ f: () => 1 }).toEqual({ f: expect.any(Function) });
  });
  it('toEqual expect.any(Number) NaN', () => {
    expect(Number.NaN).toEqual(expect.any(Number));
  });
  it('toEqual expect.any(BigInt)', () => {
    expect(1n).toEqual(expect.any(BigInt));
  });
  it('toEqual expect.any(Object) null', () => {
    expect(null).toEqual(expect.any(Object));
  });
  it('toEqual expect.any(Uint8Array) Buffer', () => {
    expect(Buffer.from([1])).toEqual(expect.any(Uint8Array));
  });
  it('toEqual expect.any(String) primitive', () => {
    expect('s').toEqual(expect.any(String));
  });
  it('toStrictEqual expect.any(Object) on undefined key', () => {
    expect({ a: undefined }).toStrictEqual({ a: expect.any(Object) });
  });

  it('toThrow string substring', () => {
    expect(boom).toThrow('boom');
  });
  it('toThrow string exact', () => {
    expect(boom).toThrow('boom xyz');
  });
  it('toThrow string mismatch', () => {
    expect(boom).toThrow('nope');
  });
  it('toThrow empty string', () => {
    expect(boom).toThrow('');
  });
  it('toThrow regex match', () => {
    expect(boom).toThrow(/bo+m/);
  });
  it('toThrow regex mismatch', () => {
    expect(boom).toThrow(/^xyz/);
  });
  it('toThrow class Error', () => {
    expect(boom).toThrow(Error);
  });
  it('toThrow class TypeError on Error', () => {
    expect(boom).toThrow(TypeError);
  });
  it('toThrow class Error on TypeError', () => {
    expect(throwsType).toThrow(Error);
  });
  it('toThrow error instance same message', () => {
    expect(boom).toThrow(new Error('boom xyz'));
  });
  it('toThrow error instance substring message', () => {
    expect(boom).toThrow(new Error('boom'));
  });
  it('toThrow error instance other class same message', () => {
    expect(boom).toThrow(new TypeError('boom xyz'));
  });
  it('toThrow no arg', () => {
    expect(boom).toThrow();
  });
  it('toThrow no arg on no throw', () => {
    expect(noThrow).toThrow();
  });
  it('toThrow string on no throw', () => {
    expect(noThrow).toThrow('boom');
  });
  it('not.toThrow on no throw', () => {
    expect(noThrow).not.toThrow();
  });
  it('not.toThrow on throw', () => {
    expect(boom).not.toThrow();
  });
  it('not.toThrow string other message', () => {
    expect(boom).not.toThrow('nope');
  });
  it('toThrow thrown string, string arg', () => {
    expect(throwsString).toThrow('plain');
  });
  it('toThrow thrown string, no arg', () => {
    expect(throwsString).toThrow();
  });
  it('toThrow thrown string, class Error', () => {
    expect(throwsString).toThrow(Error);
  });
  it('toThrow thrown object with message', () => {
    expect(throwsObj).toThrow('obj message');
  });
  it('toThrow non-function actual', () => {
    expect(5).toThrow();
  });
  it('toThrowError string', () => {
    expect(boom).toThrowError('boom');
  });
  it('toThrowError regex', () => {
    expect(boom).toThrowError(/xyz$/);
  });

  it('rejects.toThrow string', async () => {
    await expect(rejectErr()).rejects.toThrow('boom');
  });
  it('rejects.toThrow string mismatch', async () => {
    await expect(rejectErr()).rejects.toThrow('nope');
  });
  it('rejects.toThrow no arg', async () => {
    await expect(rejectErr()).rejects.toThrow();
  });
  it('rejects.toThrow regex', async () => {
    await expect(rejectErr()).rejects.toThrow(/rejected/);
  });
  it('rejects.toThrow class', async () => {
    await expect(rejectErr()).rejects.toThrow(Error);
  });
  it('rejects.toThrow on resolved', async () => {
    await expect(resolveVal()).rejects.toThrow();
  });
  it('rejects.toThrow on rejected string', async () => {
    await expect(rejectStr()).rejects.toThrow('rejected');
  });
  it('rejects.toBe on rejected string', async () => {
    await expect(rejectStr()).rejects.toBe('rejected string');
  });
  it('rejects with function actual', async () => {
    await expect(rejectErr).rejects.toThrow('boom');
  });
  it('rejects with non-promise actual', async () => {
    await expect(5).rejects.toThrow();
  });
  it('rejects.not.toThrow', async () => {
    await expect(rejectErr()).rejects.not.toThrow('nope');
  });
  it('resolves.toBe', async () => {
    await expect(resolveVal()).resolves.toBe(7);
  });
  it('resolves.toBe mismatch', async () => {
    await expect(resolveVal()).resolves.toBe(8);
  });
  it('resolves.toBeUndefined', async () => {
    await expect(Promise.resolve()).resolves.toBeUndefined();
  });
  it('resolves on rejected', async () => {
    await expect(rejectErr()).resolves.toBe(7);
  });
  it('resolves.toEqual', async () => {
    await expect(Promise.resolve({ a: 1 })).resolves.toEqual({ a: 1 });
  });
  it('rejects not awaited (pass case)', () => {
    expect(rejectErr()).rejects.toThrow('boom');
  });
  it('rejects not awaited (fail case)', () => {
    expect(rejectErr()).rejects.toThrow('nope');
  });
  it('rejects returned (fail case)', () => {
    return expect(rejectErr()).rejects.toThrow('nope');
  });

  it('toMatchObject subset', () => {
    expect({ a: 1, b: 2 }).toMatchObject({ a: 1 });
  });
  it('toMatchObject nested subset', () => {
    expect({ a: { b: 1, c: 2 } }).toMatchObject({ a: { b: 1 } });
  });
  it('toMatchObject array element subset', () => {
    expect([{ a: 1, b: 2 }]).toMatchObject([{ a: 1 }]);
  });
  it('toMatchObject array length differs', () => {
    expect([{ a: 1 }, { a: 2 }]).toMatchObject([{ a: 1 }]);
  });
  it('toMatchObject missing key', () => {
    expect({ a: 1 }).toMatchObject({ b: 1 });
  });
  it('toMatchObject undefined expected vs missing', () => {
    expect({ a: 1 }).toMatchObject({ b: undefined });
  });
  it('toMatchObject descriptor', () => {
    const holder = {
      get x() {
        return 1;
      },
    };
    const descriptor = Object.getOwnPropertyDescriptor(holder, 'x');
    expect(descriptor).toMatchObject({ enumerable: true, configurable: true });
  });
  it('toMatchObject class instance vs plain', () => {
    expect(new A()).toMatchObject({ x: 1 });
  });
  it('toMatchObject plain vs class instance', () => {
    expect({ x: 1 }).toMatchObject(new A());
  });
  it('toMatchObject Uint8Array in subset', () => {
    const actual = { k: Uint8Array.of(1), z: 2 };
    expect(actual).toMatchObject({ k: Uint8Array.of(1) });
  });
  it('toMatchObject non-object actual', () => {
    expect(5).toMatchObject({});
  });

  it('toHaveProperty own', () => {
    expect({ a: 1 }).toHaveProperty('a');
  });
  it('toHaveProperty missing', () => {
    expect({ a: 1 }).toHaveProperty('b');
  });
  it('toHaveProperty undefined value', () => {
    expect({ a: undefined }).toHaveProperty('a');
  });
  it('toHaveProperty dotted path', () => {
    expect({ a: { b: { c: 3 } } }).toHaveProperty('a.b.c');
  });
  it('toHaveProperty dotted path value', () => {
    expect({ a: { b: { c: 3 } } }).toHaveProperty('a.b.c', 3);
  });
  it('toHaveProperty dotted path wrong value', () => {
    expect({ a: { b: { c: 3 } } }).toHaveProperty('a.b.c', 4);
  });
  it('toHaveProperty array path', () => {
    expect({ a: { 'b.c': 1 } }).toHaveProperty(['a', 'b.c']);
  });
  it('toHaveProperty index path', () => {
    expect({ a: [10, 20] }).toHaveProperty('a[1]', 20);
  });
  it('toHaveProperty dotted key literal', () => {
    expect({ 'a.b': 1 }).toHaveProperty('a.b');
  });
  it('toHaveProperty prototype getter', () => {
    expect(new WithGetter()).toHaveProperty('g', 2);
  });
  it('toHaveProperty inherited method', () => {
    expect({}).toHaveProperty('toString');
  });
  it('toHaveProperty value deep equal', () => {
    expect({ a: { b: 1 } }).toHaveProperty('a', { b: 1 });
  });
  it('toHaveProperty value with undefined key', () => {
    expect({ a: { b: 1, c: undefined } }).toHaveProperty('a', { b: 1 });
  });
  it('toHaveProperty on null', () => {
    expect(null).toHaveProperty('a');
  });
  it('not.toHaveProperty missing', () => {
    expect({}).not.toHaveProperty('a');
  });

  it('toBeTypeOf number', () => {
    expect(1).toBeTypeOf('number');
  });
  it('toBeTypeOf number NaN', () => {
    expect(Number.NaN).toBeTypeOf('number');
  });
  it('toBeTypeOf bigint', () => {
    expect(1n).toBeTypeOf('bigint');
  });
  it('toBeTypeOf number on bigint', () => {
    expect(1n).toBeTypeOf('number');
  });
  it('toBeTypeOf object null', () => {
    expect(null).toBeTypeOf('object');
  });
  it('toBeTypeOf function class', () => {
    expect(A).toBeTypeOf('function');
  });
  it('toBeTypeOf invalid type name', () => {
    expect(1).toBeTypeOf('integer' as 'number');
  });

  it('toBeNull null', () => {
    expect(null).toBeNull();
  });
  it('toBeNull undefined', () => {
    expect(undefined).toBeNull();
  });
  it('toBeUndefined undefined', () => {
    expect(undefined).toBeUndefined();
  });
  it('toBeUndefined null', () => {
    expect(null).toBeUndefined();
  });
  it('toBeDefined null', () => {
    expect(null).toBeDefined();
  });
  it('toBeDefined undefined', () => {
    expect(undefined).toBeDefined();
  });
  it('not.toBeNull 0', () => {
    expect(0).not.toBeNull();
  });

  it('toBeInstanceOf Buffer is Uint8Array', () => {
    expect(Buffer.from([1])).toBeInstanceOf(Uint8Array);
  });
  it('toBeInstanceOf Uint8Array is Buffer', () => {
    expect(Uint8Array.of(1)).toBeInstanceOf(Buffer);
  });
  it('toBeInstanceOf primitive number', () => {
    expect(1).toBeInstanceOf(Number);
  });
  it('toBeInstanceOf subclass', () => {
    expect(new TypeError('x')).toBeInstanceOf(Error);
  });
  it('toBeInstanceOf non-constructor arg', () => {
    expect({}).toBeInstanceOf({} as unknown as ObjectConstructor);
  });

  it('toHaveLength array', () => {
    expect([1, 2]).toHaveLength(2);
  });
  it('toHaveLength string', () => {
    expect('abc').toHaveLength(3);
  });
  it('toHaveLength Uint8Array', () => {
    expect(Uint8Array.of(1)).toHaveLength(1);
  });
  it('toHaveLength object length prop', () => {
    expect({ length: 4 }).toHaveLength(4);
  });
  it('toHaveLength wrong', () => {
    expect([1]).toHaveLength(2);
  });
  it('toHaveLength no length', () => {
    expect({}).toHaveLength(0);
  });
  it('toHaveLength Map', () => {
    expect(new Map([[1, 1]])).toHaveLength(1);
  });

  it('toContain array primitive', () => {
    expect([1, 2]).toContain(2);
  });
  it('toContain array object identity', () => {
    expect([{ a: 1 }]).toContain({ a: 1 });
  });
  it('toContain string substring', () => {
    expect('hello world').toContain('lo w');
  });
  it('toContain string missing', () => {
    expect('hello').toContain('z');
  });
  it('toContain Set', () => {
    expect(new Set([1])).toContain(1);
  });
  it('toContain Uint8Array', () => {
    expect(Uint8Array.of(1, 2)).toContain(2);
  });
  it('toContain NaN', () => {
    expect([Number.NaN]).toContain(Number.NaN);
  });
  it('toContain string on non-string number', () => {
    expect('123').toContain(2 as unknown as string);
  });
  it('not.toContain array', () => {
    expect(['a']).not.toContain('b');
  });
  it('not.toContain present', () => {
    expect(['a']).not.toContain('a');
  });

  it('toMatch regex', () => {
    expect('export { LiveBackend }').toMatch(/export\s*\{\s*LiveBackend\b/);
  });
  it('toMatch string substring', () => {
    expect('abc').toMatch('b');
  });
  it('toMatch string regex chars literal', () => {
    expect('a.c').toMatch('a.c');
  });
  it('toMatch string regex chars not regex', () => {
    expect('abc').toMatch('a.c');
  });
  it('toMatch global regex reuse', () => {
    const r = /a/g;
    expect('a').toMatch(r);
    expect('a').toMatch(r);
  });
  it('toMatch non-string actual', () => {
    expect(5).toMatch(/5/);
  });
  it('not.toMatch', () => {
    expect('abc').not.toMatch(/z/);
  });

  it('toBeGreaterThan number', () => {
    expect(2).toBeGreaterThan(1);
  });
  it('toBeGreaterThan equal', () => {
    expect(1).toBeGreaterThan(1);
  });
  it('toBeGreaterThan bigint', () => {
    expect(2n).toBeGreaterThan(1n);
  });
  it('toBeGreaterThan bigint vs number', () => {
    expect(2n).toBeGreaterThan(1);
  });
  it('toBeGreaterThan NaN', () => {
    expect(Number.NaN).toBeGreaterThan(0);
  });
  it('toBeGreaterThan string actual', () => {
    expect('2' as unknown as number).toBeGreaterThan(1);
  });
  it('toBeGreaterThanOrEqual equal', () => {
    expect(1).toBeGreaterThanOrEqual(1);
  });
  it('toBeLessThan', () => {
    expect(1).toBeLessThan(2);
  });
  it('toBeLessThan fail', () => {
    expect(2).toBeLessThan(1);
  });
  it('toBeLessThanOrEqual equal bigint', () => {
    expect(1n).toBeLessThanOrEqual(1n);
  });

  it('expect with message fail', () => {
    expect(1, 'custom message').toBe(2);
  });
  it('unknown matcher', () => {
    (expect(1) as unknown as { toBeFoo(): void }).toBeFoo();
  });
});

describe('mocks', () => {
  it('toHaveBeenCalledWith pass', () => {
    const f = vi.fn();
    f(1, { a: 1 });
    expect(f).toHaveBeenCalledWith(1, { a: 1 });
  });
  it('toHaveBeenCalledWith any call matches', () => {
    const f = vi.fn();
    f(1);
    f(2);
    expect(f).toHaveBeenCalledWith(1);
  });
  it('toHaveBeenCalledWith fail', () => {
    const f = vi.fn();
    f(1);
    expect(f).toHaveBeenCalledWith(2);
  });
  it('toHaveBeenCalledWith never called', () => {
    const f = vi.fn();
    expect(f).toHaveBeenCalledWith(1);
  });
  it('toHaveBeenCalledWith undefined key ignored', () => {
    const f = vi.fn();
    f({ a: 1, b: undefined });
    expect(f).toHaveBeenCalledWith({ a: 1 });
  });
  it('toHaveBeenCalledWith class vs plain', () => {
    const f = vi.fn();
    f(new A());
    expect(f).toHaveBeenCalledWith({ x: 1 });
  });
  it('toHaveBeenCalledWith extra arg', () => {
    const f = vi.fn();
    f(1, 2);
    expect(f).toHaveBeenCalledWith(1);
  });
  it('toHaveBeenCalledWith trailing undefined', () => {
    const f = vi.fn();
    f(1);
    expect(f).toHaveBeenCalledWith(1, undefined);
  });
  it('toHaveBeenCalledWith expect.any', () => {
    const f = vi.fn();
    f(() => 1);
    expect(f).toHaveBeenCalledWith(expect.any(Function));
  });
  it('toHaveBeenCalledWith same ref class (ContractState-like)', () => {
    const f = vi.fn();
    f({ v9: A });
    expect(f).toHaveBeenCalledWith({ v9: A });
  });
  it('toHaveBeenCalledWith on non-mock', () => {
    expect(() => 1).toHaveBeenCalledWith(1);
  });
  it('toHaveBeenCalledTimes pass', () => {
    const f = vi.fn();
    f();
    f();
    expect(f).toHaveBeenCalledTimes(2);
  });
  it('toHaveBeenCalledTimes fail', () => {
    const f = vi.fn();
    f();
    expect(f).toHaveBeenCalledTimes(2);
  });
  it('not.toHaveBeenCalledWith', () => {
    const f = vi.fn();
    f(1);
    expect(f).not.toHaveBeenCalledWith(2);
  });
  it('vi.fn returns undefined by default', () => {
    const f = vi.fn();
    expect(f()).toBeUndefined();
  });
  it('vi.fn with impl', () => {
    const f = vi.fn((a: number) => a + 1);
    expect(f(1)).toBe(2);
    expect(f.mock.calls).toEqual([[1]]);
  });
  it('mockResolvedValueOnce then default', async () => {
    const f = vi.fn();
    f.mockResolvedValueOnce('one').mockResolvedValueOnce(null);
    expect(await f()).toBe('one');
    expect(await f()).toBeNull();
    expect(f()).toBeUndefined();
  });
  it('mockResolvedValue persists', async () => {
    const f = vi.fn();
    f.mockResolvedValue(3);
    expect(await f()).toBe(3);
    expect(await f()).toBe(3);
  });
  it('mockImplementation', async () => {
    const f = vi.fn();
    f.mockImplementation(async (a: number) => a * 2);
    expect(await f(2)).toBe(4);
  });
  it('once queue wins over mockImplementation', async () => {
    const f = vi.fn();
    f.mockImplementation(async () => 'impl');
    f.mockResolvedValueOnce('once');
    expect(await f()).toBe('once');
    expect(await f()).toBe('impl');
  });
  it('mock.calls records args', () => {
    const f = vi.fn();
    f(1, 2);
    f();
    expect(f.mock.calls).toEqual([[1, 2], []]);
  });
  it('mock.calls[0]?.[0] identity', () => {
    const f = vi.fn();
    const o = {};
    f(o);
    expect(f.mock.calls[0]?.[0]).toBe(o);
  });
  it('clearAllMocks clears calls, keeps mockImplementation', () => {
    const f = vi.fn();
    f.mockImplementation(() => 'impl');
    f(1);
    vi.clearAllMocks();
    expect(f.mock.calls).toEqual([]);
    expect(f()).toBe('impl');
  });
  it('clearAllMocks and the once queue', async () => {
    const f = vi.fn();
    f.mockResolvedValueOnce('once');
    vi.clearAllMocks();
    expect(await f()).toBe('once');
  });
  it('clearAllMocks and mockResolvedValue', async () => {
    const f = vi.fn();
    f.mockResolvedValue('v');
    vi.clearAllMocks();
    expect(await f()).toBe('v');
  });
  it('clearAllMocks and vi.fn(impl)', () => {
    const f = vi.fn(() => 'ctor-impl');
    vi.clearAllMocks();
    expect(f()).toBe('ctor-impl');
  });
  it('mock.results and this', () => {
    const f = vi.fn(() => 5);
    f();
    expect(f.mock.results).toEqual([{ type: 'return', value: 5 }]);
  });
});
