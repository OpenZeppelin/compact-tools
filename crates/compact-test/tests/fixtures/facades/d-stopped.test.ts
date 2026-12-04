import { it, vi } from 'vitest';

vi.mock('pkg-a', () => ({ value: 1 }));

it('never yields after vi.mock', async () => {
  await import('pkg-a');
  for (;;) {}
}, 50);
