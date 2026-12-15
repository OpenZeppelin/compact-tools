import { expect, it, vi } from 'vitest';
import * as double from './src/double.ts';

it('a spy on a module namespace export', () => {
  const spy = vi.spyOn(double, 'double');
  expect(double.double(2)).toBe(4);
  expect(spy).toHaveBeenCalledTimes(1);
});

it('fetch on another object', () => {
  vi.spyOn({} as Record<string, () => void>, 'fetch');
});
