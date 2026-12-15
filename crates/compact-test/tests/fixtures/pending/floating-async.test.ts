import { expect, it } from 'vitest';

it('forgets to await an assertion behind a 0 ms timer', () => {
  (async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(1).toBe(2);
  })();
});
