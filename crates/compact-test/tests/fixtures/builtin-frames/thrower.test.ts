import { boom } from 'lib-under-test';
import { it } from 'vitest';

it('throws inside a built-in', () => {
  boom();
});
