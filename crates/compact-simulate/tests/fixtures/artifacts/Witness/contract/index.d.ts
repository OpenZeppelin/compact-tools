import type * as __compactRuntime from '@midnightntwrk/compact-runtime-v1';

export type ZswapCoinPublicKey = { bytes: Uint8Array };

export type ContractAddress = { bytes: Uint8Array };

export type Either<A, B> = { is_left: boolean; left: A; right: B };

export type Maybe<T> = { is_some: boolean; value: T };

export type Witnesses<PS> = {
  wit_secretBytes(context: __compactRuntime.WitnessContext<Ledger, PS>): [PS, Uint8Array];
  wit_secretFieldPlusArg(context: __compactRuntime.WitnessContext<Ledger, PS>,
                         arg1_0: bigint): [PS, bigint];
  wit_secretUintPlusArgs(context: __compactRuntime.WitnessContext<Ledger, PS>,
                         arg1_0: bigint,
                         arg2_0: bigint): [PS, bigint];
}

export type ImpureCircuits<PS> = {
  setBytes(context: __compactRuntime.CircuitContext<PS>): Promise<__compactRuntime.CircuitResults<PS, []>>;
  setField(context: __compactRuntime.CircuitContext<PS>, arg_0: bigint): Promise<__compactRuntime.CircuitResults<PS, []>>;
  setUint(context: __compactRuntime.CircuitContext<PS>,
          arg1_0: bigint,
          arg2_0: bigint): Promise<__compactRuntime.CircuitResults<PS, []>>;
}

export type ProvableCircuits<PS> = {
  setBytes(context: __compactRuntime.CircuitContext<PS>): Promise<__compactRuntime.CircuitResults<PS, []>>;
  setField(context: __compactRuntime.CircuitContext<PS>, arg_0: bigint): Promise<__compactRuntime.CircuitResults<PS, []>>;
  setUint(context: __compactRuntime.CircuitContext<PS>,
          arg1_0: bigint,
          arg2_0: bigint): Promise<__compactRuntime.CircuitResults<PS, []>>;
}

export type PureCircuits = {
}

export type Circuits<PS> = {
  setBytes(context: __compactRuntime.CircuitContext<PS>): Promise<__compactRuntime.CircuitResults<PS, []>>;
  setField(context: __compactRuntime.CircuitContext<PS>, arg_0: bigint): Promise<__compactRuntime.CircuitResults<PS, []>>;
  setUint(context: __compactRuntime.CircuitContext<PS>,
          arg1_0: bigint,
          arg2_0: bigint): Promise<__compactRuntime.CircuitResults<PS, []>>;
}

export type Ledger = {
  readonly _valBytes: Uint8Array;
  readonly _valField: bigint;
  readonly _valUint: bigint;
}

export declare class Contract<PS = any, W extends Witnesses<PS> = Witnesses<PS>> {
  witnesses: W;
  circuits: Circuits<PS>;
  impureCircuits: ImpureCircuits<PS>;
  provableCircuits: ProvableCircuits<PS>;
  constructor(witnesses: W);
  initialState(context: __compactRuntime.ConstructorContext<PS>): Promise<__compactRuntime.ConstructorResult<PS>>;
}

export declare function ledger(state: __compactRuntime.StateValue | __compactRuntime.ChargedState): Ledger;
export declare const pureCircuits: PureCircuits;
export declare const expectedVk: Record<string, string>;
export declare const circuitSignatures: __compactRuntime.CircuitSignatures;
export declare const declaredInterfaces: __compactRuntime.DeclaredInterfaces;
