import { expect, it } from 'vitest';

expect(new Promise(() => {})).resolves.toBe(1);

it('passes', () => {});
