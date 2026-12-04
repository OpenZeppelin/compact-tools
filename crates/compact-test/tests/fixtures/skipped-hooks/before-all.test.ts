import { beforeAll, describe, expect, it } from 'vitest';

describe.skip('skipped suite', () => {
  beforeAll(() => {
    throw new Error('beforeAll ran in a skipped suite');
  });
  it('never runs', () => {});
});

it('passes', () => {
  expect(1).toBe(1);
});
