import { beforeEach, describe, expect, it } from 'vitest';

const never = () => new Promise(() => {});

it('uses the run timeout', never);

describe('timeouts', () => {
  it('never settles', never, 50);

  it('runs after the timed-out test', () => {
    expect(1).toBe(1);
  }, 60_000);
});

describe('describe timeout', { timeout: 60 }, () => {
  it('inherits it', never);
  it('is overridden by its own', { timeout: 70 }, never);
});

describe.skipIf(false)('through skipIf', { timeout: 80 }, () => {
  it('inherits it', never);
});

describe('hook timeout', () => {
  beforeEach(never, 90);

  it('fails with the hook timeout', () => {});
});
