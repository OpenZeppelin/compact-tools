import { it } from 'vitest';

it('leaves a rejection behind three immediates', () => {
  const settled = new Promise((resolve) => {
    setImmediate(() => setImmediate(() => setImmediate(resolve)));
  });
  settled.then(() => {
    throw new Error('rejection');
  });
});
