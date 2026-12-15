export function failNow(count: number): never {
  throw new Error(`sync boom ${count}`);
}

export async function failLater(count: number): Promise<never> {
  await Promise.resolve();
  throw new Error(`async boom ${count}`);
}
