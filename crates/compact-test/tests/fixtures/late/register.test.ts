import { afterEach, describe, expect, it } from 'vitest';

it('registers a test while running', () => {
  it('inner', () => {});
});

it('registers a describe while running', () => {
  describe('inner', () => {});
});

it('registers a hook while running', () => {
  afterEach(() => {});
});

it('passes after them', () => {
  expect(1).toBe(1);
});
