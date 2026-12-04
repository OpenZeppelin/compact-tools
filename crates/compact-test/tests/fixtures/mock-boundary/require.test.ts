import { expect, it, vi } from 'vitest';

vi.mock('#plain', () => ({ value: 'mocked' }));

it('refuses require of a mocked specifier', async () => {
  const { requirePlain } = await import('./src/requires-plain.cjs');
  let code: unknown;
  try {
    requirePlain();
  } catch (error) {
    code = (error as { code?: unknown }).code;
  }
  expect(code).toBe('ERR_REQUIRE_ESM');
});
