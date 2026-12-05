import { describe, expect, it } from 'vitest';

console.log('SPEC RAN');

describe('outer', () => {
  describe('inner', () => {
    it('leaf one', () => {
      expect(1).toBe(1);
    });

    it('leaf two', () => {
      expect(1).toBe(1);
    });
  });
});
