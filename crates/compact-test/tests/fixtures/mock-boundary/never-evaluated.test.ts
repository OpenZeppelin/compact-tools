import { expect, it, vi } from 'vitest';

const runs = { factory: 0 };
const mocked = { value: 'mocked' };

vi.mock('#throws', () => {
  runs.factory += 1;
  return mocked;
});

it('gives the mock to a dynamic import from the spec', async () => {
  const namespace = await import('#throws');
  expect(namespace.value).toBe('mocked');
});

it('gives the mock to a static import in source', async () => {
  const { read } = await import('./src/reads-throws.ts');
  expect(read()).toBe('mocked');
});

it('ran the factory once', () => {
  expect(runs.factory).toBe(1);
});
