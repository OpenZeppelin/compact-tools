import { expect, it, vi } from 'vitest';

vi.mock('pkg-a', () => ({ value: 1 }));

it('fails after importing the mock', async () => {
  const namespace = await import('pkg-a');
  expect(namespace.value).toBe(2);
});
