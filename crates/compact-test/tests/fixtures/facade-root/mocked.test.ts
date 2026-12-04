import { readdirSync } from 'node:fs';
import { expect, it, vi } from 'vitest';

vi.mock('ghost-pkg', () => ({ value: 1 }));

it('leaves the root as committed while the facade exists', async () => {
  const mod = await import('ghost-pkg');
  expect(mod.value).toBe(1);
  expect(readdirSync(process.cwd()).sort()).toEqual(['mocked.test.ts']);
});
