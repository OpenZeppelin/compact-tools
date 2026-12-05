import { describe, expect, it, vi } from 'vitest';

const INTERNAL = [
  'compact-simulate/internal/index.ts',
  'compact-test/internal/runner',
];

describe('a spec cannot reach simulator internals', () => {
  it('by the bare name', async () => {
    const load = import('compact-simulate/internal/index.ts');
    await expect(load).rejects.toThrow('runner modules only');
  });

  it('by the engine URL', async () => {
    const load = import('engine:compact-simulate/internal/index.ts');
    await expect(load).rejects.toThrow('runner modules only');
  });

  it('through vi.mock', () => {
    for (const specifier of INTERNAL) {
      expect(() => vi.mock(specifier, () => ({}))).toThrow(
        'vi.mock supports bare package specifiers only',
      );
    }
  });
});
