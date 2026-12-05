import { expect, it, vi } from 'vitest';

vi.mock('#sim', () => ({ where: 'mock' }));

it('a mock wins over a redirect', async () => {
  const sim = await import('#sim');
  expect(sim.where).toBe('mock');
});
