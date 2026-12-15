import { expect, it } from 'vitest';

// The second immediate fires in the runner's last turn, outside every test and hook.
it('passes and leaves a nested immediate that never yields', () => {
  setImmediate(() => {
    setImmediate(() => {
      for (;;) {}
    });
  });
  expect(1).toBe(1);
});
