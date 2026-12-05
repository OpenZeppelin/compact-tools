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

  it('by a static import in a helper', async () => {
    const load = import('./imports-internal.ts');
    await expect(load).rejects.toThrow('runner modules only');
  });

  it('through require', async () => {
    const { default: messages } = await import('./requires-internal.cjs');
    expect(messages).toHaveLength(2);
    for (const message of messages) {
      expect(message).toContain('runner modules only');
    }
  });

  it('through vi.mock', () => {
    for (const specifier of INTERNAL) {
      expect(() => vi.mock(specifier, () => ({}))).toThrow(
        'vi.mock supports bare package specifiers only',
      );
    }
  });
});
