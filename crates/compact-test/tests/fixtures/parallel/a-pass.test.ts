import { expect, it } from 'vitest';

process.stdout.write('noise from the top level\n');

it('passes', () => {
  console.log('noise from a test');
  expect(1).toBe(1);
});
