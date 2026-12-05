import { expect, it } from 'vitest';

it('registered before the reset', () => {
  expect(1).toBe(2);
});

const runner = await import('compact-test/internal/runner');
runner.begin({
  relative: 'reset.test.ts',
  ci: false,
  testTimeout: 5000,
  hookTimeout: 10000,
  namePattern: null,
});

it('registered after the reset', () => {
  expect(1).toBe(1);
});
