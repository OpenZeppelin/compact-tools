import { describe, expect, it } from 'vitest';

const rows: number[] = [];

describe('skipped sibling', () => {
  it.skip('wip', () => {});
  describe('empty table', () => {
    it.each(rows)('row %i', (row) => {
      expect(row).toBe(-1);
    });
  });
});
