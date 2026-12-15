import { expect, it, vi } from 'vitest';

const settled = <T>(value: T) => new Promise<T>((resolve) => resolve(value));
Promise.resolve = (() => settled(undefined)) as typeof Promise.resolve;
Promise.reject = (() => settled(undefined)) as typeof Promise.reject;

it('never settles', () => new Promise(() => {}), 50);

it('rejects', async () => {
  throw new Error('boom');
});

it('resolves to another value', async () => {
  await expect(settled(2)).resolves.toBe(undefined);
});

it('rejects a function that throws at once', async () => {
  await expect(() => {
    throw new Error('at once');
  }).rejects.toThrow('later');
});

it('mocks a resolved value', async () => {
  const fetchValue = vi.fn().mockResolvedValue(3);
  expect(await fetchValue()).toBe(3);
});
