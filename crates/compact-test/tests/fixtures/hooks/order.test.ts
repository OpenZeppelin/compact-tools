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
    log.push('outer beforeEach');
  });

  afterEach(() => {
    log.push('outer afterEach 1');
  });

  // biome-ignore lint/suspicious/noDuplicateTestHooks: checks two afterEach run in reverse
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

describe('check', () => {
  it('saw every hook in order', () => {
    expect(log.join(', ')).toBe(
      [
        'root beforeAll',
        'root beforeEach',
        'outer beforeEach',
        'first',
        'outer afterEach 2',
        'outer afterEach 1',
        'root afterEach',
        'root cleanup',
        'root beforeEach',
        'outer beforeEach',
        'second',
        'outer afterEach 2',
        'outer afterEach 1',
        'root afterEach',
        'root cleanup',
        'root beforeEach',
        'outer beforeEach',
        'third',
        'outer afterEach 2',
        'outer afterEach 1',
        'root afterEach',
        'root cleanup',
        'root beforeEach',
      ].join(', '),
    );
  });
});

afterAll(() => {
  log.push('root afterAll');
});
