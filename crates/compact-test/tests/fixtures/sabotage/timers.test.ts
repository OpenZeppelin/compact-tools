import { expect, it } from 'vitest';

globalThis.setTimeout = (() => 0) as unknown as typeof setTimeout;
globalThis.clearTimeout = (() => {}) as typeof clearTimeout;

it('never settles', () => new Promise(() => {}), 50);

it('passes', () => {
  expect(1).toBe(1);
});
