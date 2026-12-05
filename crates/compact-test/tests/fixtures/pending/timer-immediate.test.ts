import { it } from 'vitest';

const fail = () => {
  throw new Error('immediate');
};

it('leaves a 0 ms timer that sets a throwing immediate', () => {
  setTimeout(() => setImmediate(fail), 0);
});
