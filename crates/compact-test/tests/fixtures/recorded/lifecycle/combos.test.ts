import { describe, expect, it } from 'vitest';

const mustNotRun = () => {
  throw new Error('a body that should not run ran');
};

describe.skip('skipped describe', () => {
  // biome-ignore lint/suspicious/noFocusedTests: only inside a skipped describe
  it.only('focused inside', mustNotRun);
  it('plain inside', mustNotRun);
});

// biome-ignore lint/suspicious/noFocusedTests: skip inside a focused describe
describe.only('focused describe', () => {
  it.skip('skipped inside', mustNotRun);
  it.todo('todo inside');
  it('plain inside', () => {
    expect(1).toBe(1);
  });

  describe.skip('skipped nested', () => {
    it('plain', mustNotRun);
  });
});

describe('plain describe', () => {
  // biome-ignore lint/suspicious/noFocusedTests: only beside a focused describe
  it.only('focused', () => {
    expect(1).toBe(1);
  });
  it('plain', mustNotRun);
});

it('plain at the top', mustNotRun);
