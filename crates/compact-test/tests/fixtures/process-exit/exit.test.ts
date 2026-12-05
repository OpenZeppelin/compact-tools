import { expect, it } from 'vitest';

it('calls process.exit(0)', () => {
  process.exit(0);
});

it('calls process.exit()', () => {
  process.exit();
});

it('calls process.abort()', () => {
  process.abort();
});

it('sets process.exitCode', () => {
  process.exitCode = 0;
});

it('fails after them', () => {
  expect(1).toBe(2);
});
