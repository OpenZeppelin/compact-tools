import { getRandomValues } from 'node:crypto';
import type { WitnessContext } from '@midnightntwrk/compact-runtime-v1';

const randomBigInt = (bits: number): bigint => {
  const bytes = Math.ceil(bits / 8);
  const buffer = new Uint8Array(bytes);
  crypto.getRandomValues(buffer);

  let result = 0n;
  for (const byte of buffer) {
    result = (result << 8n) | BigInt(byte);
  }

  const max = 1n << BigInt(bits);
  return result % max;
};

export interface IWitnessWitnesses<L, P> {
  wit_secretBytes(context: WitnessContext<L, P>): [P, Uint8Array];
  wit_secretFieldPlusArg(
    context: WitnessContext<L, P>,
    arg: bigint,
  ): [P, bigint];
  wit_secretUintPlusArgs(
    context: WitnessContext<L, P>,
    arg1: bigint,
    arg2: bigint,
  ): [P, bigint];
}

export type WitnessPrivateState = {
  secretBytes: Buffer;
  secretField: bigint;
  secretUint: bigint;
};

export const WitnessPrivateState = {
  generate: (): WitnessPrivateState => {
    return {
      secretBytes: getRandomValues(Buffer.alloc(32)),
      secretField: randomBigInt(222),
      secretUint: randomBigInt(128),
    };
  },
};

export const WitnessWitnesses = <L>(): IWitnessWitnesses<
  L,
  WitnessPrivateState
> => ({
  wit_secretBytes(
    context: WitnessContext<L, WitnessPrivateState>,
  ): [WitnessPrivateState, Uint8Array] {
    return [context.privateState, context.privateState.secretBytes];
  },
  wit_secretFieldPlusArg(
    context: WitnessContext<L, WitnessPrivateState>,
    arg: bigint,
  ): [WitnessPrivateState, bigint] {
    return [context.privateState, context.privateState.secretField + arg];
  },
  wit_secretUintPlusArgs(
    context: WitnessContext<L, WitnessPrivateState>,
    arg1: bigint,
    arg2: bigint,
  ): [WitnessPrivateState, bigint] {
    return [
      context.privateState,
      context.privateState.secretUint + arg1 + arg2,
    ];
  },
});

/**
 * The witness set with the ledger type param `L` erased to `unknown` which is exactly
 * what `ReturnType<typeof WitnessWitnesses>` yields, and what a simulator built
 * from this factory uses as its witnesses type. Prefer this alias over spelling
 * out `IWitnessWitnesses<unknown, WitnessPrivateState>`, so the `unknown` reads
 * as intentional (the erased `L`) rather than arbitrary.
 */
export type WitnessWitnessSet = ReturnType<typeof WitnessWitnesses>;
