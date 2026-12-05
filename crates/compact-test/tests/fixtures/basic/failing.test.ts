import { describe, expect, it } from 'vitest';

describe('failing', () => {
  it('fails a matcher', () => {
    expect(1).toBe(2);
  });

  it('fails an async body', async () => {
    await Promise.resolve();
    throw new Error('async boom');
  });

  it('still runs after failures', () => {
    expect('a').toBe('a');
  });
});
