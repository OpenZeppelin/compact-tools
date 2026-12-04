import {
  afterAll,
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
} from 'vitest';

const log: string[] = [];

beforeAll(() => {
  log.push('root beforeAll');
});

beforeEach(() => {
  log.push('root beforeEach');
  return () => {
    log.push('root cleanup');
  };
});

afterEach(() => {
  log.push('root afterEach');
});

describe('outer', () => {
  beforeEach(() => {
    log.push('outer beforeEach 1');
  });

  // biome-ignore lint/suspicious/noDuplicateTestHooks: checks the declaration order
  beforeEach(() => {
    log.push('outer beforeEach 2');
  });

  afterEach(() => {
    log.push('outer afterEach 1');
  });

  // biome-ignore lint/suspicious/noDuplicateTestHooks: checks the reverse order
  afterEach(() => {
    log.push('outer afterEach 2');
  });

  it('first', () => {
    log.push('first');
  });

  describe('inner', () => {
    it('second', () => {
      log.push('second');
    });
  });

  it('third, declared after the nested describe', () => {
    log.push('third');
  });
});

describe('scoped', () => {
  beforeAll(() => {
    log.push('scoped beforeAll 1');
    return () => {
      log.push('scoped teardown 1');
    };
  });

  // biome-ignore lint/suspicious/noDuplicateTestHooks: checks two teardowns
  beforeAll(() => {
    log.push('scoped beforeAll 2');
    return () => {
      log.push('scoped teardown 2');
    };
  });

  afterAll(() => {
    log.push('scoped afterAll 1');
  });

  // biome-ignore lint/suspicious/noDuplicateTestHooks: checks the reverse order
  afterAll(() => {
    log.push('scoped afterAll 2');
  });

  it('fourth', () => {
    log.push('fourth');
  });
});

describe('hooks only', () => {
  beforeAll(() => {
    log.push('empty beforeAll');
  });

  afterAll(() => {
    log.push('empty afterAll');
  });
});

describe('check', () => {
  it('saw every hook in order', () => {
    expect(log).toEqual([
      'root beforeAll',
      'root beforeEach',
      'outer beforeEach 1',
      'outer beforeEach 2',
      'first',
      'outer afterEach 2',
      'outer afterEach 1',
      'root afterEach',
      'root cleanup',
      'root beforeEach',
      'outer beforeEach 1',
      'outer beforeEach 2',
      'second',
      'outer afterEach 2',
      'outer afterEach 1',
      'root afterEach',
      'root cleanup',
      'root beforeEach',
      'outer beforeEach 1',
      'outer beforeEach 2',
      'third',
      'outer afterEach 2',
      'outer afterEach 1',
      'root afterEach',
      'root cleanup',
      'scoped beforeAll 1',
      'scoped beforeAll 2',
      'root beforeEach',
      'fourth',
      'root afterEach',
      'root cleanup',
      'scoped afterAll 2',
      'scoped afterAll 1',
      'scoped teardown 2',
      'scoped teardown 1',
      'empty beforeAll',
      'empty afterAll',
      'root beforeEach',
    ]);
  });
});
