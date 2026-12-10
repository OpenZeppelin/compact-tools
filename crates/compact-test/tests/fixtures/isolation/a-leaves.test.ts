import { expect, it } from 'vitest';
import { count } from './counter.ts';

type Engine = { config: { cwd: string } };

it('changes globals, env, cwd and timers', () => {
  (globalThis as unknown as Record<string, unknown>).leak = 1;
  process.env.LEAK = '1';
  delete process.env.KEPT;
  const host = globalThis as unknown as Record<symbol, Engine>;
  host[Symbol.for('compact-engine.internal')].config.cwd = '/';
  setInterval(() => {}, 1);
  setTimeout(() => {
    throw new Error('a timer left by another file');
  }, 2_147_483_647);
  expect(count()).toBe(1);
});
