import { describe, expect, it } from 'vitest';

const bytes = (...values: number[]) => new Uint8Array(values).buffer;
const view = (...values: number[]) => new DataView(bytes(...values));

class Bag {
  #items: number[];
  constructor(items: number[]) {
    this.#items = items;
  }
  *[Symbol.iterator]() {
    yield* this.#items;
  }
}

class OtherBag {
  #items: number[];
  constructor(items: number[]) {
    this.#items = items;
  }
  *[Symbol.iterator]() {
    yield* this.#items;
  }
}

function* counter(limit: number) {
  for (let index = 0; index < limit; index += 1) yield index;
}

class LooseSet extends Set<number> {
  has(): boolean {
    return undefined as unknown as boolean;
  }
}

class Coded extends Error {
  code: number;
  constructor(message: string, code: number) {
    super(message);
    this.code = code;
  }
}

const throwing = (value: unknown) => () => {
  throw value;
};

const named = (errorName: string) => {
  const error = new Error('m');
  Object.defineProperty(error, 'name', { value: errorName });
  return error;
};

class TaggedA {
  get [Symbol.toStringTag]() {
    return 'Same';
  }
}

class TaggedB {
  get [Symbol.toStringTag]() {
    return 'Same';
  }
}

class TaggedC {
  get [Symbol.toStringTag]() {
    return 'Other';
  }
}

describe('array keys', () => {
  it('toEqual array with an extra key', () => {
    expect(Object.assign([1], { extra: 1 })).toEqual([1]);
  });
  it('toStrictEqual array with an extra key', () => {
    expect(Object.assign([1], { extra: 1 })).toStrictEqual([1]);
  });
  it('toEqual arrays with the same extra key', () => {
    expect(Object.assign([1], { extra: 1 })).toEqual(
      Object.assign([1], { extra: 1 }),
    );
  });
  it('toEqual array with an undefined extra key', () => {
    expect(Object.assign([1], { extra: undefined })).toEqual([1]);
  });
  it('toStrictEqual array with an undefined extra key', () => {
    expect(Object.assign([1], { extra: undefined })).toStrictEqual([1]);
  });
  it('toEqual match result against an array', () => {
    expect('abc'.match(/b/)).toEqual(['b']);
  });
  it('toEqual two match results', () => {
    expect('abc'.match(/b/)).toEqual('abc'.match(/b/));
  });
  it('toEqual typed array with an extra key', () => {
    const extra = Object.assign(new Uint8Array([1]), { extra: 1 });
    expect(extra).toEqual(new Uint8Array([1]));
  });
  it('toStrictEqual typed array with an extra key', () => {
    const extra = Object.assign(new Uint8Array([1]), { extra: 1 });
    expect(extra).toStrictEqual(new Uint8Array([1]));
  });
  it('toEqual map with an extra key', () => {
    expect(Object.assign(new Map(), { extra: 1 })).toEqual(new Map());
  });
  it('toEqual set with an extra key', () => {
    expect(Object.assign(new Set(), { extra: 1 })).toEqual(new Set());
  });
  it('toEqual array with a key one past the largest index', () => {
    expect(Object.assign([1], { '4294967295': 1 })).toEqual([1]);
  });
});

describe('urls', () => {
  it('toEqual different urls', () => {
    expect(new URL('http://a/')).toEqual(new URL('http://b/'));
  });
  it('toEqual equal urls', () => {
    expect(new URL('http://a/x')).toEqual(new URL('http://a/x'));
  });
  it('toStrictEqual different urls', () => {
    expect(new URL('http://a/')).toStrictEqual(new URL('http://b/'));
  });
});

describe('aggregate errors', () => {
  it('toEqual different inner errors', () => {
    const a = new AggregateError([new Error('a')], 'm');
    expect(a).toEqual(new AggregateError([new Error('b')], 'm'));
  });
  it('toEqual equal inner errors', () => {
    const a = new AggregateError([new Error('a')], 'm');
    expect(a).toEqual(new AggregateError([new Error('a')], 'm'));
  });
  it('toStrictEqual different inner errors', () => {
    const a = new AggregateError([new Error('a')], 'm');
    expect(a).toStrictEqual(new AggregateError([new Error('b')], 'm'));
  });
});

describe('iterables', () => {
  it('toEqual custom iterables with different members', () => {
    expect(new Bag([1])).toEqual(new Bag([2]));
  });
  it('toEqual custom iterables with equal members', () => {
    expect(new Bag([1, 2])).toEqual(new Bag([1, 2]));
  });
  it('toStrictEqual custom iterables with different members', () => {
    expect(new Bag([1])).toStrictEqual(new Bag([2]));
  });
  it('toEqual custom iterables of different lengths', () => {
    expect(new Bag([1])).toEqual(new Bag([1, 2]));
  });
  it('toEqual custom iterables of different classes', () => {
    expect(new Bag([1])).toEqual(new OtherBag([1]));
  });
  it('toEqual generators with different members', () => {
    expect(counter(1)).toEqual(counter(2));
  });
  it('toEqual generators with equal members', () => {
    expect(counter(2)).toEqual(counter(2));
  });
});

describe('set subclass', () => {
  it('toContain on a set whose has returns undefined', () => {
    expect(new LooseSet([1])).toContain(2);
  });
  it('not.toContain on a set whose has returns undefined', () => {
    expect(new LooseSet([1])).not.toContain(1);
  });
  it('toContain a member of a set subclass', () => {
    expect(new LooseSet([1])).toContain(1);
  });
  it('toContain NaN in a set', () => {
    expect(new Set([Number.NaN])).toContain(Number.NaN);
  });
});

describe('buffers', () => {
  it('toStrictEqual ArrayBuffers with different bytes', () => {
    expect(bytes(1, 2)).toStrictEqual(bytes(3, 4));
  });
  it('toStrictEqual ArrayBuffers of different lengths', () => {
    expect(bytes(1, 2)).toStrictEqual(bytes(1, 2, 3));
  });
  it('toStrictEqual ArrayBuffers with equal bytes', () => {
    expect(bytes(1, 2)).toStrictEqual(bytes(1, 2));
  });
  it('not.toStrictEqual ArrayBuffers with different bytes', () => {
    expect(bytes(1, 2)).not.toStrictEqual(bytes(3, 4));
  });
  it('toStrictEqual objects holding different ArrayBuffers', () => {
    expect({ key: bytes(1, 2) }).toStrictEqual({ key: bytes(9, 9) });
  });
  it('toEqual ArrayBuffers with different bytes', () => {
    expect(bytes(1, 2)).toEqual(bytes(3, 4));
  });
  it('toStrictEqual DataViews with different bytes', () => {
    expect(view(1, 2)).toStrictEqual(view(3, 4));
  });
  it('toStrictEqual DataViews of different lengths', () => {
    expect(view(1, 2)).toStrictEqual(view(1, 2, 3));
  });
  it('toStrictEqual DataViews with equal bytes', () => {
    expect(view(1, 2)).toStrictEqual(view(1, 2));
  });
  it('toEqual DataViews with different bytes', () => {
    expect(view(1, 2)).toEqual(view(3, 4));
  });
});

describe('classes', () => {
  it('toEqual a promise against an empty object', () => {
    expect(Promise.resolve(1)).toEqual({});
  });
  it('toEqual an ArrayBuffer against an empty object', () => {
    expect(bytes(1)).toEqual({});
  });
  it('toEqual objects holding an ArrayBuffer and an empty object', () => {
    expect({ k: bytes(1) }).toEqual({ k: {} });
  });
  it('toEqual an ArrayBuffer against a DataView', () => {
    expect(bytes(1, 2)).toEqual(view(1, 2));
  });
  it('toEqual a generator object against an empty object', () => {
    expect(counter(1)).toEqual({});
  });
  it('toEqual a JSON round trip that loses an ArrayBuffer', () => {
    const value = { id: 1, data: bytes(1, 2) };
    expect(JSON.parse(JSON.stringify(value))).toEqual(value);
  });
  it('toEqual a DataView against an empty object', () => {
    expect(view(1)).toEqual({});
  });
  it('toEqual an empty object against a DataView', () => {
    expect({}).toEqual(view(1));
  });
  it('toEqual objects holding a DataView and an empty object', () => {
    expect({ k: view(1) }).toEqual({ k: {} });
  });
  it('toEqual instances with the same toStringTag', () => {
    expect(new TaggedA()).toEqual(new TaggedB());
  });
  it('toEqual instances with different toStringTags', () => {
    expect(new TaggedA()).toEqual(new TaggedC());
  });
  it('toEqual a TextEncoder against an empty object', () => {
    expect(new TextEncoder()).toEqual({});
  });
  it('toEqual an empty object against a TextEncoder', () => {
    expect({}).toEqual(new TextEncoder());
  });
  it('toEqual two TextEncoders', () => {
    expect(new TextEncoder()).toEqual(new TextEncoder());
  });
});

describe('toThrow error instance', () => {
  it('a different cause', () => {
    const thrown = new Error('m', { cause: 1 });
    expect(throwing(thrown)).toThrow(new Error('m', { cause: 2 }));
  });
  it('the same cause', () => {
    const thrown = new Error('m', { cause: 1 });
    expect(throwing(thrown)).toThrow(new Error('m', { cause: 1 }));
  });
  it('a different own field', () => {
    expect(throwing(new Coded('m', 1))).toThrow(new Coded('m', 2));
  });
  it('the same own field', () => {
    expect(throwing(new Coded('m', 1))).toThrow(new Coded('m', 1));
  });
  it('a different own name', () => {
    const expected = new Error('m');
    expected.name = 'Other';
    expect(throwing(new Error('m'))).toThrow(expected);
  });
  it('a different own field under rejects', async () => {
    const rejected = Promise.reject(new Coded('m', 1));
    await expect(rejected).rejects.toThrow(new Coded('m', 2));
  });
  it('not with a different own field', () => {
    expect(throwing(new Coded('m', 1))).not.toThrow(new Coded('m', 2));
  });
  it('a cause on the thrown error only', () => {
    const thrown = new Error('m', { cause: 1 });
    expect(throwing(thrown)).toThrow(new Error('m'));
  });
  it('a cause on the expected error only', () => {
    expect(throwing(new Error('m'))).toThrow(new Error('m', { cause: 1 }));
  });
  it('a non-enumerable own name on the thrown error', () => {
    expect(throwing(named('Other'))).toThrow(new Error('m'));
  });
});

describe('error equality', () => {
  it('toEqual with a cause on the actual error only', () => {
    expect(new Error('m', { cause: 1 })).toEqual(new Error('m'));
  });
  it('toEqual with a cause on the expected error only', () => {
    expect(new Error('m')).toEqual(new Error('m', { cause: 1 }));
  });
  it('toStrictEqual with a cause on the actual error only', () => {
    expect(new Error('m', { cause: 1 })).toStrictEqual(new Error('m'));
  });
  it('toStrictEqual with a cause on the expected error only', () => {
    expect(new Error('m')).toStrictEqual(new Error('m', { cause: 1 }));
  });
  it('toEqual objects holding an error with a cause on one side', () => {
    expect({ e: new Error('m', { cause: 1 }) }).toEqual({ e: new Error('m') });
  });
  it('toEqual with a non-enumerable own name on the actual error', () => {
    expect(named('Other')).toEqual(new Error('m'));
  });
  it('toEqual with a non-enumerable own name on the expected error', () => {
    expect(new Error('m')).toEqual(named('Other'));
  });
  it('toEqual with the same non-enumerable own name', () => {
    expect(named('Other')).toEqual(named('Other'));
  });
});

const thrownValues: [string, unknown, string, RegExp][] = [
  ['null', null, 'null', /null/],
  ['undefined', undefined, 'undefined', /undefined/],
  ['42', 42, '42', /42/],
  ["'str'", 'str', 'str', /str/],
  ['{}', {}, 'object', /object/],
  ["{ message: 'm' }", { message: 'm' }, 'm', /m/],
];

describe('toThrow a thrown value by kind of argument', () => {
  for (const [label, value, text, regex] of thrownValues) {
    it(`${label} with no argument`, () => {
      expect(throwing(value)).toThrow();
    });
    it(`${label} against ''`, () => {
      expect(throwing(value)).toThrow('');
    });
    it(`${label} against '${text}'`, () => {
      expect(throwing(value)).toThrow(text);
    });
    it(`${label} against /^$/`, () => {
      expect(throwing(value)).toThrow(/^$/);
    });
    it(`${label} against ${regex}`, () => {
      expect(throwing(value)).toThrow(regex);
    });
  }
  it('not with null against its text', () => {
    expect(throwing(null)).not.toThrow('null');
  });
  it('a numeric message against its text', () => {
    expect(throwing({ message: 5 })).toThrow('5');
  });
  it('a numeric message against a regexp', () => {
    expect(throwing({ message: 5 })).toThrow(/5/);
  });
});

const oddMessages: [string, unknown][] = [
  ['5', 5],
  ['null', null],
  ['{}', {}],
];

describe('toThrow a thrown object whose message is not a string', () => {
  for (const [label, message] of oddMessages) {
    it(`${label} against 'm'`, () => {
      expect(throwing({ message })).toThrow('m');
    });
    it(`not with ${label} against 'm'`, () => {
      expect(throwing({ message })).not.toThrow('m');
    });
    it(`${label} against /m/`, () => {
      expect(throwing({ message })).toThrow(/m/);
    });
    it(`not with ${label} against /m/`, () => {
      expect(throwing({ message })).not.toThrow(/m/);
    });
  }
});

describe('toThrow a thrown non-error', () => {
  it('a number against its text', () => {
    expect(throwing(42)).toThrow('42');
  });
  it('a number against a regexp', () => {
    expect(throwing(42)).toThrow(/42/);
  });
  it('a number against any text', () => {
    expect(throwing(42)).toThrow(/./);
  });
  it('a plain object against any text', () => {
    expect(throwing({})).toThrow(/./);
  });
  it('a plain object against its text', () => {
    expect(throwing({})).toThrow('object');
  });
  it('an object with a message', () => {
    expect(throwing({ message: 'boom' })).toThrow('boom');
  });
  it('a string', () => {
    expect(throwing('boom')).toThrow('boom');
  });
  it('a number with no argument', () => {
    expect(throwing(42)).toThrow();
  });
  it('not with a number against its text', () => {
    expect(throwing(42)).not.toThrow('42');
  });
});

describe('sizes and signs', () => {
  it('toEqual with one more expected key', () => {
    expect({ a: 1 }).toEqual({ a: 1, b: 2 });
  });
  it('toStrictEqual with one more expected key', () => {
    expect({ a: 1 }).toStrictEqual({ a: 1, b: 2 });
  });
  it('toMatchObject with one more expected key', () => {
    expect({ a: 1 }).toMatchObject({ a: 1, b: 2 });
  });
  it('a set against a superset', () => {
    expect(new Set([1])).toEqual(new Set([1, 2]));
  });
  it('a Float64Array 0 against -0', () => {
    expect(new Float64Array([0])).toEqual(new Float64Array([-0]));
  });
  it('a Float64Array NaN against NaN', () => {
    const nan = new Float64Array([Number.NaN]);
    expect(nan).toEqual(new Float64Array([Number.NaN]));
  });
});
