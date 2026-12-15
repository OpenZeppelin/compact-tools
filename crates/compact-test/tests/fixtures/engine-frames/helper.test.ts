import { it } from 'vitest';

function decode(input: unknown): Buffer {
  return Buffer.from(input as string);
}

it('throws from an engine script', () => {
  decode(undefined);
});
