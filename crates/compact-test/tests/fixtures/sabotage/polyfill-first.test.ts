import './patch.ts';
import { expect, it } from 'vitest';

it('fails a matcher after a polyfill imported first', () => {
  expect(1).toBe(2);
});
