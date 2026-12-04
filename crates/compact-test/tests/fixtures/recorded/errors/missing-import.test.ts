import { expect, it } from 'vitest';
import { value } from './not-there.ts';

it('never runs', () => {
  expect(value).toBe(1);
});
