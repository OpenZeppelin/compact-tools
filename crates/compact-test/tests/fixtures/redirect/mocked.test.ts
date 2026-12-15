import { expect, it, vi } from 'vitest';

vi.mock('#sim', () => ({ where: 'mock' }));
vi.mock('fake-pkg', () => ({ where: 'mock' }));

it('a mock wins over a redirect', async () => {
  const sim = await import('#sim');
  expect(sim.where).toBe('mock');
});

it('a mock reaches the imports of a built-in', async () => {
  const builtin = await import('./src/uses-pkg.js');
  expect(builtin.where).toBe('mock');
  expect(await builtin.later()).toBe('mock');
});
