import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';

const rejected = (message: string) => Promise.reject(new Error(message));

describe('beforeEach', () => {
  beforeEach(() => {
    expect(rejected('each')).rejects.toThrow('each');
  });

  it('owns the unawaited assertion', () => {
    expect(1).toBe(1);
  });
});

describe('afterEach', () => {
  afterEach(() => {
    expect(rejected('after')).rejects.toThrow('nope');
  });

  it('owns the failing unawaited assertion', () => {
    expect(1).toBe(1);
  });
});

describe('beforeEach awaited', () => {
  beforeEach(async () => {
    await expect(rejected('each')).rejects.toThrow('each');
  });

  it('passes', () => {
    expect(1).toBe(1);
  });
});

describe('beforeAll', () => {
  beforeAll(() => {
    expect(rejected('all')).rejects.toThrow('nope');
  });

  it('runs under the suite', () => {
    expect(1).toBe(1);
  });
});

describe('returned from the body', () => {
  it('counts as awaited', () => {
    return expect(rejected('body')).rejects.toThrow('body');
  });
});
