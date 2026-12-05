import { afterAll, it } from 'vitest';

afterAll(() => {
  for (;;) {}
});

it('runs before the hook', () => {});
