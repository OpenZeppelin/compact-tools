import { describe, expect, it } from 'vitest';

describe('a stubbed clock', () => {
  it('still times out', () => {
    Date.now = () => 0;
    performance.now = () => 0;
    return new Promise(() => {});
  }, 50);

  it('does not time out a fast test', () => {
    Date.now = () => 1e15;
    performance.now = () => 1e15;
    expect(1).toBe(1);
  }, 60_000);
});
