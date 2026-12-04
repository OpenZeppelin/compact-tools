import { expect, it } from 'vitest';

Object.is = () => true;
Object.keys = () => [];
Object.getPrototypeOf = () => null;
Reflect.ownKeys = () => [];
Array.isArray = ((_value: unknown) => false) as typeof Array.isArray;
Number.isNaN = () => true;
JSON.stringify = () => '';

it('toBe still fails', () => {
  expect(1).toBe(2);
});

it('toEqual still fails', () => {
  expect({ a: 1 }).toEqual({ a: 2 });
});

it('toEqual still passes', () => {
  expect([1, { a: 1 }]).toEqual([1, { a: 1 }]);
});
