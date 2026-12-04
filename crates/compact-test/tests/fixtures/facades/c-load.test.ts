import { it, vi } from 'vitest';

vi.mock('pkg-a', () => ({ value: 1 }));

it('is never reported', () => {});

throw new Error('load fails after vi.mock');
