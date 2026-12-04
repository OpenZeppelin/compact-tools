import { beforeAll, it } from 'vitest';

beforeAll(() => {
  for (;;) {}
}, 50);

it('never runs', () => {});
