import { describe, it } from 'vitest';

describe('skipped by an option', { skip: true }, () => {
  it('runs', () => {});
});
