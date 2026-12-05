import { afterEach, beforeEach, describe, expect, it } from 'vitest';

const never = () => new Promise(() => {});
const state = { continued: false };

it('uses the run timeout', never);

describe('timeouts', () => {
  it('never settles', never, 50);

  it('runs after the timed-out test', () => {
    expect(1).toBe(1);
  }, 60_000);

  it('spins past its timeout and returns', () => {
    const start = performance.now();
    while (performance.now() - start < 200) {
      // Spin without yielding.
    }
  }, 50);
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

  it('fails with the hook timeout', () => {
    expect(1).toBe(1);
  }, 60_000);
});

describe('afterEach timeout', () => {
  afterEach(never, 95);

  it('fails a passing body', () => {
    expect(1).toBe(1);
  }, 60_000);
});

describe('continuation', () => {
  it('times out, then continues later', async () => {
    await new Promise((resolve) => setTimeout(resolve, 300));
    state.continued = true;
  }, 30);

  it('sees the continuation after waiting past it', async () => {
    await new Promise((resolve) => setTimeout(resolve, 1_000));
    expect(state.continued).toBe(true);
  }, 60_000);
});
