import { expect, it, vi } from 'vitest';

vi.mock('fake-pkg', () => ({ value: 'e' }));

it('sees its own mock', async () => {
  const { value } = await import('fake-pkg');
  expect(value).toBe('e');
});
