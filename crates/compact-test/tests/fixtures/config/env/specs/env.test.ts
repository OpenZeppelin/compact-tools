import { expect, it } from 'vitest';

it('sees the given environment with [test.env] on top', () => {
  expect(Object.keys(process.env).sort().join(',')).toBe('OVERRIDE,PINNED');
  expect(process.env.PINNED).toBe('host');
  expect(process.env.OVERRIDE).toBe('config');
});
