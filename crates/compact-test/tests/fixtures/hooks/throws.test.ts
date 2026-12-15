import {
  afterAll,
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
} from 'vitest';

const seen = { afterAll: false, skippedBodyRan: false };

describe('beforeAll throws', () => {
  beforeAll(() => {
    throw new Error('beforeAll boom');
  });

  afterAll(() => {
    seen.afterAll = true;
  });

  it('is skipped', () => {
    seen.skippedBodyRan = true;
  });

  it('is skipped too', () => {
    seen.skippedBodyRan = true;
  });
});

describe('beforeEach throws', () => {
  beforeEach(() => {
    throw new Error('beforeEach boom');
  });

  it('fails with the hook error', () => {
    expect(1).toBe(1);
  });
});

describe('afterEach throws', () => {
  afterEach(() => {
    throw new Error('afterEach boom');
  });

  it('fails a passing body', () => {
    expect(1).toBe(1);
  });

  it('keeps its own error first', () => {
    throw new Error('own boom');
  });
});

describe('after the others', () => {
  it('saw the afterAll of the failed beforeAll scope', () => {
    expect(seen.afterAll).toBe(true);
    expect(seen.skippedBodyRan).toBe(false);
  });
});
