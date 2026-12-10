import { value } from 'fake-pkg';

export function useFake(arg: string): string {
  return value(arg);
}
