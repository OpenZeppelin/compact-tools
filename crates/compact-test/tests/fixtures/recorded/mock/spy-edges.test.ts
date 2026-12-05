import { describe, expect, it, vi } from 'vitest';

class Point {
  x: number;
  constructor(x: number) {
    this.x = x;
  }
}

describe('new on a mock', () => {
  it('constructs a spied class and records the call', () => {
    const holder = { Point };
    const spy = vi.spyOn(holder, 'Point');
    const point = new holder.Point(3);
    expect(point).toBeInstanceOf(Point);
    expect(point).toBeInstanceOf(holder.Point);
    expect(point.x).toBe(3);
    expect(spy.mock.calls).toStrictEqual([[3]]);
    expect(spy.mock.results[0]?.value).toBe(point);
  });

  it('constructs a spied function as an instance of it', () => {
    function Legacy(this: { x: number }, x: number) {
      this.x = x;
    }
    const holder = { Legacy };
    const spy = vi.spyOn(holder, 'Legacy');
    const Spied = holder.Legacy as unknown as new (x: number) => { x: number };
    const made = new Spied(5);
    expect(made).toBeInstanceOf(Legacy);
    expect(made.x).toBe(5);
    expect(spy).toHaveBeenCalledTimes(1);
  });

  it('records the call of a constructor that throws', () => {
    class Broken {
      constructor() {
        throw new Error('broken');
      }
    }
    const holder = { Broken };
    const spy = vi.spyOn(holder, 'Broken');
    expect(() => new holder.Broken()).toThrow('broken');
    expect(spy).toHaveBeenCalledTimes(1);
    expect(spy.mock.results[0]?.type).toBe('throw');
  });

  it('constructs through vi.fn of a class', () => {
    const Made = vi.fn(Point) as unknown as new (x: number) => Point;
    const point = new Made(7);
    expect(point).toBeInstanceOf(Point);
    expect(point.x).toBe(7);
  });
});

describe('the spy function', () => {
  it('keeps the original name and length', () => {
    const math = {
      add(a: number, b: number) {
        return a + b;
      },
    };
    const spy = vi.spyOn(math, 'add');
    expect(spy.name).toBe('add');
    expect(spy.length).toBe(2);
  });

  it('names vi.fn Mock with the implementation length', () => {
    expect(vi.fn().name).toBe('Mock');
    expect(vi.fn().length).toBe(0);
    expect(vi.fn((a: number, b: number) => a + b).length).toBe(2);
  });

  it('keeps the own properties of the original', () => {
    const tagged = Object.assign((x: number) => x, { tag: 'kept' });
    const holder = { tagged };
    vi.spyOn(holder, 'tagged');
    expect((holder.tagged as unknown as { tag: string }).tag).toBe('kept');
  });
});

describe('restore and clear', () => {
  it('restoreAllMocks puts the original back after a manual write', () => {
    const original = () => 1;
    const holder = { pick: original };
    const spy = vi.spyOn(holder, 'pick');
    spy.mockRestore();
    holder.pick = () => 2;
    vi.restoreAllMocks();
    expect(holder.pick).toBe(original);
  });

  it('a restore leaves a captured calls array as it was', () => {
    const holder = { echo: (x: number) => x };
    const spy = vi.spyOn(holder, 'echo');
    holder.echo(1);
    const calls = spy.mock.calls;
    spy.mockRestore();
    expect(calls).toStrictEqual([[1]]);
    expect(spy.mock.calls).toStrictEqual([]);
  });

  it('clearAllMocks leaves a captured calls array as it was', () => {
    const mock = vi.fn();
    mock(1);
    const calls = mock.mock.calls;
    const results = mock.mock.results;
    vi.clearAllMocks();
    expect(calls).toStrictEqual([[1]]);
    expect(results).toHaveLength(1);
    expect(mock.mock.calls).toStrictEqual([]);
    mock(2);
    expect(mock).toHaveBeenCalledTimes(1);
    expect(mock.mock.calls).toStrictEqual([[2]]);
  });
});

describe('a missing key', () => {
  it('on a function names the function', () => {
    const target = (() => 1) as unknown as Record<string, () => void>;
    expect(() => vi.spyOn(target, 'absent')).toThrow(
      'The property "absent" is not defined on the function.',
    );
  });

  it('on a class names the function', () => {
    const target = Point as unknown as Record<string, () => void>;
    expect(() => vi.spyOn(target, 'absent')).toThrow(
      'The property "absent" is not defined on the function.',
    );
  });

  it('on an object names the object', () => {
    const target = {} as Record<string, () => void>;
    expect(() => vi.spyOn(target, 'absent')).toThrow(
      'The property "absent" is not defined on the object.',
    );
  });
});
