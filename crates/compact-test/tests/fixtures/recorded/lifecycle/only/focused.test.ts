import { describe, it } from 'vitest';

describe('file with only', () => {
  // biome-ignore lint/suspicious/noFocusedTests: what this fixture checks
  it.only('focused', () => {});

  it('unfocused', () => {
    throw new Error('an unfocused test ran');
  });
});
