import { it } from 'vitest';

it.each([1])('row %i', { retry: 2 }, () => {});
