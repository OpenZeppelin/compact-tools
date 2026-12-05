import { it } from 'vitest';

const fail = () => {
  throw new Error('immediate');
};

it('leaves a throw behind two immediates', () => {
  setImmediate(() => setImmediate(fail));
});
