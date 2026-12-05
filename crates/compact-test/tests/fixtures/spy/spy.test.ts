import { describe, expect, it, vi } from 'vitest';
import * as helper from './src/helper.ts';

type Globals = Record<string, unknown>;
const globals = globalThis as unknown as Globals;

describe('a spy on an absent web global', () => {
  it('records calls, returns undefined and is deleted by mockRestore', () => {
    expect('fetch' in globalThis).toBe(false);
    const fetchSpy = vi.spyOn(globalThis, 'fetch');
    expect(typeof globalThis.fetch).toBe('function');
    expect(globalThis.fetch('https://example.test')).toBeUndefined();
    expect(fetchSpy).toHaveBeenCalledWith('https://example.test');
    fetchSpy.mockRestore();
    expect('fetch' in globalThis).toBe(false);
  });

  it('is deleted by restoreAllMocks', () => {
    vi.spyOn(globalThis, 'fetch');
    vi.restoreAllMocks();
    expect('fetch' in globalThis).toBe(false);
  });

  it('puts back an own accessor that held no value', () => {
    const get = () => undefined;
    Object.defineProperty(globalThis, 'fetch', { get, configurable: true });
    const fetchSpy = vi.spyOn(globalThis, 'fetch');
    expect(globals.fetch).toBe(fetchSpy);
    fetchSpy.mockRestore();
    expect(Object.getOwnPropertyDescriptor(globalThis, 'fetch')?.get).toBe(get);
    Reflect.deleteProperty(globalThis, 'fetch');
  });
});

describe('vi.spyOn throws on', () => {
  it('an access type', () => {
    const target = { value: 1 };
    expect(() => vi.spyOn(target, 'value', 'get')).toThrow(
      "compact-test: vi.spyOn with access type 'get' is not supported",
    );
  });

  it('a module namespace', () => {
    expect(() => vi.spyOn(helper, 'double')).toThrow(TypeError);
    expect(helper.double(2)).toBe(4);
  });

  it('the internal global', () => {
    const internal = globals[
      Symbol.for('compact-test.internal') as unknown as string
    ] as Record<string, () => void>;
    expect(() => vi.spyOn(internal, 'plan')).toThrow(TypeError);
  });
});
