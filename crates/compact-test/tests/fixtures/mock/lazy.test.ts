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

  it('clears calls and keeps the implementation', () => {
    vi.clearAllMocks();
    expect(fake.value).toHaveBeenCalledTimes(0);
    expect(fake.value()).toBe('mocked');
  });
});

describe('vi.fn', () => {
  it('uses a once value before the implementation', async () => {
    const spy = vi.fn(() => 'impl');
    spy.mockResolvedValueOnce(1);
    expect(await spy()).toBe(1);
    expect(spy()).toBe('impl');
    expect(spy.mock.calls).toEqual([[], []]);
  });
});

describe('fails', () => {
  it('a call matcher on a plain function', () => {
    expect(() => {}).toHaveBeenCalledTimes(1);
  });

  it('vi.useFakeTimers', () => {
    (vi as any).useFakeTimers();
  });

  it('mockReturnValue', () => {
    vi.fn().mockReturnValue(1);
  });

  it('a relative vi.mock', () => {
    vi.mock('./src/uses-fake.ts', () => ({}));
  });

  it('mocking an imported package again', () => {
    vi.mock('fake-pkg', () => ({}));
  });
});
