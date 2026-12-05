import { describe, expect, it, vi } from 'vitest';

describe('toHaveBeenCalled', () => {
  it('passes once a mock was called', () => {
    const mock = vi.fn();
    mock();
    expect(mock).toHaveBeenCalled();
    expect(vi.fn()).not.toHaveBeenCalled();
  });

  it('fails on a mock never called', () => {
    expect(vi.fn()).toHaveBeenCalled();
  });

  it('fails under not on a mock called twice', () => {
    const mock = vi.fn();
    mock();
    mock();
    expect(mock).not.toHaveBeenCalled();
  });

  it('fails on a plain function', () => {
    expect(() => 1).toHaveBeenCalled();
  });
});
