import { expect, it, vi } from 'vitest';
import { read } from './src/reads-fake.ts';

vi.mock('#fake', () => ({ value: 'mocked' }));

it('never runs', () => {
  expect(read()).toBe('mocked');
});
