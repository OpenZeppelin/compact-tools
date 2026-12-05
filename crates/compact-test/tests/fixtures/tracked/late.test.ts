import { afterEach, expect, it } from 'vitest';

const seen: string[] = [];

afterEach(() => {
  seen.push('afterEach');
});

it('leaves an assertion that fails after the body returned', () => {
  const late = new Promise((_resolve, reject) => {
    setImmediate(() => reject(new Error('boom')));
  });
  expect(late).rejects.toThrow('nope');
});

it('ran afterEach once before this test', () => {
  expect(seen).toEqual(['afterEach']);
});
