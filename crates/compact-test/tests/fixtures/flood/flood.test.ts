import { it } from 'vitest';

it('writes 10 MB to the console', () => {
  const line = 'x'.repeat(1_000_000);
  for (let index = 0; index < 10; index += 1) console.log(line);
});

it('never yields', () => {
  for (;;) {}
}, 50);
