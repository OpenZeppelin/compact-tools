import { expect, it } from 'vitest';
import { count } from './counter.ts';

it('sees none of the first file', () => {
  const host = globalThis as unknown as Record<string, unknown>;
  expect(host.leak).toBeUndefined();
  expect(process.env.LEAK).toBeUndefined();
  expect(process.env.KEPT).toBe('yes');
  expect(process.cwd()).toBe(process.env.EXPECTED_CWD);
  expect(count()).toBe(1);
});
