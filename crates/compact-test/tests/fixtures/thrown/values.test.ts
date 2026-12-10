import { expect, it } from 'vitest';

const raise = (value: unknown): never => {
  throw value;
};

const hostile = new Proxy(
  {},
  {
    get() {
      throw new Error('get trap');
    },
    getPrototypeOf() {
      throw new Error('prototype trap');
    },
    ownKeys() {
      throw new Error('ownKeys trap');
    },
  },
);

it('throws undefined', () => raise(undefined));
it('throws null', () => raise(null));
it('throws a number', () => raise(42));
it('throws a string', () => raise('plain'));
it('throws an empty string', () => raise(''));
it('throws a null-prototype object', () => raise(Object.create(null)));
it('throws an object whose message getter throws', () => {
  const value = {
    get message() {
      throw new Error('message getter');
    },
  };
  raise(value);
});
it('throws an error whose stack getter throws', () => {
  const error = new Error('with a bad stack');
  Object.defineProperty(error, 'stack', {
    get() {
      throw new Error('stack getter');
    },
  });
  raise(error);
});
it('throws a proxy whose traps throw', () => raise(hostile));
it('fails a matcher on a value that cannot be displayed', () => {
  expect(hostile).toBe(1);
});
it('fails a matcher on a null-prototype object', () => {
  expect(Object.create(null)).toBe(1);
});
it('still runs after them', () => {
  expect(1).toBe(1);
});
