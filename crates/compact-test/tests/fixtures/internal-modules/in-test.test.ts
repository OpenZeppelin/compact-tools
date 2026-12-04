import { it } from 'vitest';

it('imports a runner module', async () => {
  await import('compact-test/internal/expect');
});
