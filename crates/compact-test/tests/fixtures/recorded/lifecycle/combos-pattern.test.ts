import { describe, expect, it } from 'vitest';

const mustNotRun = () => {
  throw new Error('a body that should not run ran');
};

describe('pattern', () => {
  // biome-ignore lint/suspicious/noFocusedTests: only together with a name pattern
  it.only('match focused', () => {
    expect(1).toBe(1);
  });
  // biome-ignore lint/suspicious/noFocusedTests: only together with a name pattern
  it.only('other focused', mustNotRun);
  it('match plain', mustNotRun);
  it.todo('match todo');
  it.skip('match skipped', mustNotRun);
});
