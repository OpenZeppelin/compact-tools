import { describe, expect, it, vi } from 'vitest';

const fake = vi.hoisted(() => ({ value: vi.fn(() => 'mocked') }));

vi.mock('fake-pkg', () => fake);

describe('a mocked package that is not installed', () => {
  it('reaches code that imports it lazily', async () => {
    const { useFake } = await import('./src/uses-fake.ts');
    expect(useFake('a')).toBe('mocked');
    expect(fake.value).toHaveBeenCalledTimes(1);
    expect(fake.value).toHaveBeenCalledWith('a');
  });

  it('exports the factory objects', async () => {
    const namespace = await import('fake-pkg');
    expect(namespace.value).toBe(fake.value);
  });

  it('fails a wrong call count', () => {
    expect(fake.value).toHaveBeenCalledTimes(3);
  });

  it('clears calls and keeps the implementation', () => {
    vi.clearAllMocks();
    expect(fake.value).toHaveBeenCalledTimes(0);
    expect(fake.value()).toBe('mocked');
  });
});
