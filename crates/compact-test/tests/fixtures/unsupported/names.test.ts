import { expect, it, vi } from 'vitest';

type Foo = { toBeFoo(): unknown };

it('not.toBeFoo', () => {
  (expect(1).not as unknown as Foo).toBeFoo();
});

it('rejects.toBeFoo', async () => {
  const assertion = expect(Promise.resolve(1)).rejects;
  await (assertion as unknown as Foo).toBeFoo();
});

it('resolves.toBeFoo', async () => {
  const assertion = expect(Promise.resolve(1)).resolves;
  await (assertion as unknown as Foo).toBeFoo();
});

it('expect.objectContaining', () => {
  (expect as unknown as { objectContaining(): void }).objectContaining();
});

it('vi.spyOn', () => {
  (vi as unknown as { spyOn(): void }).spyOn();
});

it('mockReturnValue', () => {
  vi.fn().mockReturnValue(1);
});
