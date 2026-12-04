import { describe, expect, it, test } from 'vitest';

const mustNotRun = () => {
  throw new Error('a body that should not run ran');
};

describe('modifiers', () => {
  it('runs', () => {
    expect(1).toBe(1);
  });
  it.skip('skip', mustNotRun);
  it.skipIf(true)('skipIf true', mustNotRun);
  it.skipIf(false)('skipIf false', () => {
    expect(1).toBe(1);
  });
  it.runIf(false)('runIf false', mustNotRun);
  it.runIf(true)('runIf true', () => {
    expect(1).toBe(1);
  });
  it.todo('todo');
  test('test is it', () => {
    expect(1).toBe(1);
  });
});

describe.skip('describe.skip', () => {
  it('inside', mustNotRun);
});

describe.skipIf(true)('describe.skipIf true', () => {
  it('inside', mustNotRun);
});

describe.runIf(false)('describe.runIf false', () => {
  it('inside', mustNotRun);
});

describe.todo('describe.todo', () => {
  it('is never registered', mustNotRun);
});
