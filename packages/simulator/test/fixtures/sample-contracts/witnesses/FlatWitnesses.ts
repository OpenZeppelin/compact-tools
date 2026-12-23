import type { WitnessContext } from '@midnightntwrk/compact-runtime-v1';

export type FlatPrivateState = { value: bigint };

export const FlatPrivateState = {
  generate: (): FlatPrivateState => ({ value: 5n }),
};

export const FlatWitnesses = <L>() => ({
  wit_value({
    privateState,
  }: WitnessContext<L, FlatPrivateState>): [FlatPrivateState, bigint] {
    return [privateState, privateState.value];
  },
});
