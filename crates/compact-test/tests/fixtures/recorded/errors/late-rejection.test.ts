import { it } from 'vitest';

it('times out, then rejects', () => {
  return new Promise((_resolve, reject) => {
    setTimeout(() => reject(new Error('late')), 100);
  });
}, 20);

it('waits past the late rejection', async () => {
  await new Promise((resolve) => setTimeout(resolve, 1_000));
}, 60_000);
