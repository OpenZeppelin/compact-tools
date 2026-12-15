import { describe, it } from 'vitest';

describe('outer', () => {
  describe('empty inside a running suite', () => {});
  it.only('focused', () => {});
});
