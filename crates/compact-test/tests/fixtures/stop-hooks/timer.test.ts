import { it } from 'vitest';

it('schedules a timer that never yields', () => {
  setTimeout(() => {
    for (;;) {}
  }, 0);
});

it('waits on a timer scheduled after it', async () => {
  // Scheduled later with the same delay, so it fires after the spinning one.
  await new Promise((resolve) => setTimeout(resolve, 0));
});
