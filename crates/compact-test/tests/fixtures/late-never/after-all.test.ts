import { afterAll, expect, it } from 'vitest';

afterAll(() => {
  setTimeout(() => {
    expect(new Promise(() => {})).resolves.toBe(1);
  }, 0);
});

it('passes', () => {});
