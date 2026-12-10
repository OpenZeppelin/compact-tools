import { describe, expect, it } from 'vitest';

const ok = () => {
  expect(1).toBe(1);
};

it.skip.only('skip.only', ok);
it.only.skip('only.skip', ok);
it.skipIf(true).only('skipIf(true).only', ok);
it.runIf(false).only('runIf(false).only', ok);
it.todo.only('todo.only', ok);
it.skip.only.each([1])('skip.only.each %i', ok);

describe.skip
  .only('describe.skip.only', () => {
    it('inside', ok);
  });

describe.runIf(false).only('describe.runIf(false).only', () => {
  it('inside', ok);
});

it('plain', ok);
