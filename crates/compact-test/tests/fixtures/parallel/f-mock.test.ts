import { expect, it, vi } from 'vitest';

vi.mock('fake-pkg', () => ({ value: 'f' }));

it('sees its own mock', async () => {
  const { value } = await import('fake-pkg');
  expect(value).toBe('f');
});
