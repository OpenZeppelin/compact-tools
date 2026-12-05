import { describe, expect, it, vi } from 'vitest';

class Greeter {
  greet() {
    return 'base';
  }
}

const shared = { double: (x: number) => x * 2 };

describe('vi.spyOn', () => {
  it('calls through with this and records calls and results', () => {
    const counter = {
      step: 2,
      add(value: number) {
        return this.step + value;
      },
    };
    const spy = vi.spyOn(counter, 'add');
    expect(counter.add(1)).toBe(3);
    expect(counter.add).toBe(spy);
    expect(spy.mock.calls).toStrictEqual([[1]]);
    expect(spy.mock.results).toStrictEqual([{ type: 'return', value: 3 }]);
    expect(vi.spyOn(counter, 'add')).toBe(spy);
    expect(spy).toHaveBeenCalledWith(1);
  });

  it('records a throw', () => {
    const target = {
      boom() {
        throw new Error('boom');
      },
    };
    const spy = vi.spyOn(target, 'boom');
    expect(() => target.boom()).toThrow('boom');
    expect(spy.mock.results.map((result) => result.type)).toStrictEqual([
      'throw',
    ]);
  });

  it('replaces the implementation and restores the original', () => {
    const counter = { add: (value: number) => value + 1 };
    const original = counter.add;
    const spy = vi.spyOn(counter, 'add').mockImplementation(() => 99);
    expect(counter.add(1)).toBe(99);
    spy.mockRestore();
    expect(counter.add).toBe(original);
    expect(spy.mock.calls).toStrictEqual([]);
    expect(spy(1)).toBe(2);
  });

  it('spies on an inherited method as an own property', () => {
    const greeter = new Greeter();
    const spy = vi.spyOn(greeter, 'greet').mockImplementation(() => 'spied');
    expect(Object.getOwnPropertyDescriptor(greeter, 'greet')).toStrictEqual({
      value: spy,
      writable: true,
      enumerable: false,
      configurable: true,
    });
    expect(Greeter.prototype.greet).not.toBe(spy);
    expect(greeter.greet()).toBe('spied');
    spy.mockRestore();
    expect(Object.getOwnPropertyDescriptor(greeter, 'greet')).toBeUndefined();
    expect(greeter.greet()).toBe('base');
  });

  it('keeps and restores the flags of an own property', () => {
    const target = {} as { hidden: () => number };
    Object.defineProperty(target, 'hidden', {
      value: () => 1,
      writable: true,
      enumerable: false,
      configurable: true,
    });
    const before = Object.getOwnPropertyDescriptor(target, 'hidden');
    const spy = vi.spyOn(target, 'hidden');
    expect(Object.getOwnPropertyDescriptor(target, 'hidden')).toStrictEqual({
      ...before,
      value: spy,
    });
    spy.mockRestore();
    expect(Object.getOwnPropertyDescriptor(target, 'hidden')).toStrictEqual(
      before,
    );
  });

  it('spies on a symbol key', () => {
    const key = Symbol('key');
    const target = { [key]: () => 3 };
    const spy = vi.spyOn(target, key);
    expect(target[key]()).toBe(3);
    expect(spy).toHaveBeenCalledTimes(1);
  });

  it('returns the mock itself for a vi.fn property', () => {
    const inner = vi.fn(() => 'inner');
    const target = { inner };
    expect(vi.spyOn(target, 'inner')).toBe(inner);
  });

  it('spies again after a restore', () => {
    const target = { call: () => 'original' };
    const first = vi.spyOn(target, 'call');
    first.mockRestore();
    const second = vi.spyOn(target, 'call');
    expect(second).not.toBe(first);
    expect(target.call).toBe(second);
  });

  it('clears spy calls with vi.clearAllMocks', () => {
    const target = { call: (value: number) => value };
    const spy = vi.spyOn(target, 'call');
    target.call(1);
    vi.clearAllMocks();
    expect(spy).toHaveBeenCalledTimes(0);
    expect(target.call).toBe(spy);
  });

  it('calls a spy made in this test', () => {
    vi.spyOn(shared, 'double');
    expect(shared.double(2)).toBe(4);
  });

  it('starts the next test with no calls', () => {
    expect(shared.double).toHaveBeenCalledTimes(0);
  });

  it('spies on console.log, which still prints', () => {
    const log = vi.spyOn(console, 'log');
    console.log('spied output');
    expect(log).toHaveBeenCalledWith('spied output');
    log.mockRestore();
  });

  it('spies on fetch without calling it', () => {
    const fetchSpy = vi.spyOn(globalThis, 'fetch');
    expect(fetchSpy).not.toHaveBeenCalled();
    fetchSpy.mockRestore();
  });

  it('restoreAllMocks restores, keeping calls and implementations', () => {
    const target = { first: () => 'first', second: () => 'second' };
    const [first, second] = [target.first, target.second];
    const spy = vi.spyOn(target, 'first').mockImplementation(() => 'spied');
    vi.spyOn(target, 'second');
    const plain = vi.fn(() => 'impl');
    plain();
    target.first();
    vi.restoreAllMocks();
    expect(target.first).toBe(first);
    expect(target.second).toBe(second);
    expect(shared.double).not.toHaveProperty('mock');
    expect(spy).toHaveBeenCalledTimes(1);
    expect(spy()).toBe('spied');
    expect(plain).toHaveBeenCalledTimes(1);
    expect(plain()).toBe('impl');
  });
});

describe('fails', () => {
  it('a missing property', () => {
    vi.spyOn({} as Record<string, () => void>, 'missing');
  });

  it('a missing symbol', () => {
    vi.spyOn({} as Record<symbol, () => void>, Symbol('key'));
  });

  it('a missing global', () => {
    vi.spyOn(globalThis as unknown as Record<string, () => void>, 'notAGlobal');
  });

  it('a number property', () => {
    vi.spyOn({ value: 1 } as unknown as Record<string, () => void>, 'value');
  });

  it('a null property', () => {
    vi.spyOn({ value: null } as unknown as Record<string, () => void>, 'value');
  });

  it('a null object', () => {
    vi.spyOn(null as unknown as Record<string, () => void>, 'call');
  });

  it('a primitive object', () => {
    vi.spyOn('text' as unknown as Record<string, () => void>, 'call');
  });

  it('a frozen property', () => {
    vi.spyOn(Object.freeze({ call: () => 1 }), 'call');
  });

  it('a wrong call count, naming the method', () => {
    const counter = { add: (value: number) => value };
    expect(vi.spyOn(counter, 'add')).toHaveBeenCalledTimes(3);
  });

  it('a spy never called', () => {
    const counter = { add: (value: number) => value };
    expect(vi.spyOn(counter, 'add')).toHaveBeenCalled();
  });

  it('a spy called when it must not be', () => {
    const counter = { add: (value: number) => value };
    const spy = vi.spyOn(counter, 'add');
    counter.add(1);
    counter.add(2);
    expect(spy).not.toHaveBeenCalled();
  });

  it('a spy called with other arguments, naming the method', () => {
    const counter = { add: (value: number) => value };
    const spy = vi.spyOn(counter, 'add');
    counter.add(1);
    expect(spy).toHaveBeenCalledWith(2);
  });
});
