import { describe, expect, it } from 'vitest';
import * as viaTs from './src/index.ts';
import { helper, where } from './src/index.js';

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
});
