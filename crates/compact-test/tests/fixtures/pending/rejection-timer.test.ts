import { it } from 'vitest';

it('leaves a rejection behind a 0 ms timer', () => {
  const settled = new Promise((resolve) => {
    setTimeout(resolve, 0);
  });
  settled.then(() => {
    throw new Error('rejection');
  });
});
