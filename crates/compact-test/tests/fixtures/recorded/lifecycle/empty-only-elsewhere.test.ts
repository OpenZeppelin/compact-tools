import { describe, it } from 'vitest';

it.only('focused', () => {});
describe('not focused', () => {
  it('a', () => {});
  describe('empty', () => {});
});
