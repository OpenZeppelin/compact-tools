import {
  afterAll,
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
} from 'vitest';

const seen = {
  afterAll: false,
  eachInFailedScope: false,
  laterBeforeEach: false,
  afterEachAfterFailedBeforeEach: false,
  skippedBodyRan: false,
};

describe('beforeAll throws', () => {
  beforeAll(() => {
    throw new Error('beforeAll boom');
  });

  beforeEach(() => {
    seen.eachInFailedScope = true;
  });

  afterAll(() => {
    seen.afterAll = true;
  });

  it('is skipped', () => {
    seen.skippedBodyRan = true;
  });

  describe('nested', () => {
    it('is skipped too', () => {
      seen.skippedBodyRan = true;
    });
  });
});

describe('beforeAll rejects', () => {
  beforeAll(async () => {
    await Promise.resolve();
    throw new Error('beforeAll async boom');
  });

  it('is skipped', () => {
    seen.skippedBodyRan = true;
  });
});

describe('beforeAll times out', () => {
  beforeAll(() => new Promise(() => {}), 30);

  it('is skipped', () => {
    seen.skippedBodyRan = true;
  });
});

describe('beforeEach throws', () => {
  beforeEach(() => {
    throw new Error('beforeEach boom');
  });

  // biome-ignore lint/suspicious/noDuplicateTestHooks: the second must not run
  beforeEach(() => {
    seen.laterBeforeEach = true;
  });

  afterEach(() => {
    seen.afterEachAfterFailedBeforeEach = true;
  });

  it('fails with the hook error', () => {
    seen.skippedBodyRan = true;
  });
});

describe('beforeEach rejects', () => {
  beforeEach(async () => {
    await Promise.resolve();
    throw new Error('beforeEach async boom');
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

describe('afterAll throws', () => {
  afterAll(() => {
    throw new Error('afterAll boom');
  });

  it('keeps its status', () => {
    expect(1).toBe(1);
  });
});

describe('after the others', () => {
  it('saw which hooks ran', () => {
    expect(seen).toEqual({
      afterAll: true,
      eachInFailedScope: false,
      laterBeforeEach: false,
      afterEachAfterFailedBeforeEach: true,
      skippedBodyRan: false,
    });
  });
});
