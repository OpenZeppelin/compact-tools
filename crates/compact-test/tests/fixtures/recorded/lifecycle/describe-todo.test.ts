import { describe, it } from 'vitest';

describe.todo('planned', () => {
  it('is todo', () => {
    throw new Error('a body that should not run ran');
  });

  describe('nested', () => {
    it.skip('is todo too', () => {
      throw new Error('a body that should not run ran');
    });
  });
});

describe.todo('bare');
