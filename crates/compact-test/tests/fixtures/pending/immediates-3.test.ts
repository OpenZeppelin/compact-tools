import { it } from 'vitest';

const fail = () => {
  throw new Error('immediate');
};

it('leaves a throw behind three immediates', () => {
  setImmediate(() => setImmediate(() => setImmediate(fail)));
});
