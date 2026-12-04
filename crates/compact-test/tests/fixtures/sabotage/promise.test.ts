import { expect, it } from 'vitest';

const OriginalPromise = Promise;
globalThis.Promise = class {} as unknown as PromiseConstructor;

it('never settles', () => new OriginalPromise(() => {}), 50);

it('fails a matcher', () => {
  expect(1).toBe(2);
});

it('passes', () => {
  expect(1).toBe(1);
});
