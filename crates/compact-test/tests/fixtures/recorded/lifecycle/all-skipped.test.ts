import { describe, it } from 'vitest';

const mustNotRun = () => {
  throw new Error('a body that should not run ran');
};

it.skip('skipped', mustNotRun);
it.todo('todo');

describe.skip('skipped describe', () => {
  it('inside', mustNotRun);
});
