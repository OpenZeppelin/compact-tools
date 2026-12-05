import { it, vi } from 'vitest';

const loose = vi.mock as unknown as (...args: unknown[]) => void;

it('refuses a relative specifier', () => {
  loose('./x.ts', () => ({}));
});

it('refuses an absolute specifier', () => {
  loose('/x.ts', () => ({}));
});

it('refuses a file URL', () => {
  loose('file:///x.ts', () => ({}));
});

it('refuses a node builtin', () => {
  loose('node:fs', () => ({}));
});

it('refuses a node builtin without its prefix', () => {
  loose('fs', () => ({}));
});

it('refuses a node builtin subpath without its prefix', () => {
  loose('fs/promises', () => ({}));
});

it('refuses a missing factory', () => {
  loose('pkg-a');
});

it('refuses an async factory', () => {
  loose('pkg-b', async () => ({}));
});

it('refuses a non-object result', () => {
  loose('pkg-c', () => 5);
});

it('refuses an engine URL of the package', () => {
  loose('engine:@openzeppelin/compact-simulator', () => ({}));
});

it('refuses an engine-main URL', () => {
  loose('engine-main:compact-test', () => ({}));
});
