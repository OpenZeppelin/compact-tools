import { afterAll, expect, it } from 'vitest';

afterAll(() => {
  (async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(1).toBe(2);
  })();
});

it('passes', () => {});
