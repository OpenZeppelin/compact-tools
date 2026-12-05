import { it } from 'vitest';
import { boom } from 'lib-under-test';

it('throws inside a built-in', () => {
  boom();
});
