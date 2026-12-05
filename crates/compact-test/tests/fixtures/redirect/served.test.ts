import { describe, expect, it } from 'vitest';
import { helper, where } from './src/index.js';
import * as viaTs from './src/index.ts';

describe('a redirected source', () => {
  it('is served by its built-in', () => {
    expect(where).toBe('builtin');
  });

  it('is one module for every spelling', async () => {
    const direct = await import('./src/helper.js');
    expect(viaTs.helper).toBe(helper);
    expect(direct.helper).toBe(helper);
  });

  it('fails when no built-in serves it', async () => {
    const load = import('./src/extra.ts');
    await expect(load).rejects.toThrow('fake-sim/internal/extra.ts');
  });

  it('fails for json and require too', async () => {
    const json = import('./src/data.json', { with: { type: 'json' } });
    await expect(json).rejects.toThrow('fake-sim/internal/data.json');
    const { default: message } = await import('./requires-src.cjs');
    expect(message).toContain('fake-sim/internal/data.json');
  });
});
