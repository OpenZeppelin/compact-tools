import { describe, it } from 'vitest';

it('runs', () => {});
describe.skip('skipped', () => {
  it('a', () => {});
  describe('empty', () => {});
});
