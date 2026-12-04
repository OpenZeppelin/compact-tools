import { expect, it } from 'vitest';

it('leaves a failing rejects assertion unawaited', () => {
  expect(Promise.reject(new Error('boom'))).rejects.toThrow('nope');
});

it('leaves a passing rejects assertion unawaited', () => {
  expect(Promise.reject(new Error('boom'))).rejects.toThrow('boom');
});

it('runs after them', () => {
  expect(1).toBe(1);
});
