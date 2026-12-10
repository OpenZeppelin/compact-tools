// Bless only: run by vitest outside the repo to record vitest.out (see README.md).
import { expect, it } from 'vitest';
import { values } from './values.ts';

it('records each row', () => {
  for (const [row, value] of values()) {
    console.log(JSON.stringify({ row, value }));
  }
  expect(values().length).toBeGreaterThan(0);
});
