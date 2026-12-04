import { expect, it } from 'vitest';

it('passes while a timer throws', async () => {
  setTimeout(() => {
    throw new Error('timer boom');
  }, 0);
  // A second 0 ms timer, scheduled after the throwing one, fires after it.
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(1).toBe(1);
});

it('leaves a rejection floating', async () => {
  Promise.reject(new Error('floating'));
  await new Promise((resolve) => setTimeout(resolve, 0));
});

it('handles a rejection after a tick', async () => {
  const rejected = Promise.reject(new Error('handled late'));
  await null;
  rejected.catch(() => {});
});
