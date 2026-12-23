import type * as __compactRuntime from '@midnightntwrk/compact-runtime-v1';

export type ZswapCoinPublicKey = { bytes: Uint8Array };

export type ContractAddress = { bytes: Uint8Array };

export type Either<A, B> = { is_left: boolean; left: A; right: B };

export type Witnesses<PS> = {
  secretNonce(context: __compactRuntime.WitnessContext<Ledger, PS>): [PS, Uint8Array];
}

export type ImpureCircuits<PS> = {
  owner(context: __compactRuntime.CircuitContext<PS>): Promise<__compactRuntime.CircuitResults<PS, Uint8Array>>;
  transferOwnership(context: __compactRuntime.CircuitContext<PS>,
                    newOwnerId_0: Uint8Array): Promise<__compactRuntime.CircuitResults<PS, []>>;
  renounceOwnership(context: __compactRuntime.CircuitContext<PS>): Promise<__compactRuntime.CircuitResults<PS, []>>;
  assertOnlyOwner(context: __compactRuntime.CircuitContext<PS>): Promise<__compactRuntime.CircuitResults<PS, []>>;
  _computeOwnerCommitment(context: __compactRuntime.CircuitContext<PS>,
                          id_0: Uint8Array,
                          counter_0: bigint): Promise<__compactRuntime.CircuitResults<PS, Uint8Array>>;
}

export type ProvableCircuits<PS> = {
  owner(context: __compactRuntime.CircuitContext<PS>): Promise<__compactRuntime.CircuitResults<PS, Uint8Array>>;
  transferOwnership(context: __compactRuntime.CircuitContext<PS>,
                    newOwnerId_0: Uint8Array): Promise<__compactRuntime.CircuitResults<PS, []>>;
  renounceOwnership(context: __compactRuntime.CircuitContext<PS>): Promise<__compactRuntime.CircuitResults<PS, []>>;
  assertOnlyOwner(context: __compactRuntime.CircuitContext<PS>): Promise<__compactRuntime.CircuitResults<PS, []>>;
  _computeOwnerCommitment(context: __compactRuntime.CircuitContext<PS>,
                          id_0: Uint8Array,
                          counter_0: bigint): Promise<__compactRuntime.CircuitResults<PS, Uint8Array>>;
}

export type PureCircuits = {
  _computeOwnerId(pk_0: Either<ZswapCoinPublicKey, ContractAddress>,
                  nonce_0: Uint8Array): Uint8Array;
}

export type Circuits<PS> = {
  owner(context: __compactRuntime.CircuitContext<PS>): Promise<__compactRuntime.CircuitResults<PS, Uint8Array>>;
  transferOwnership(context: __compactRuntime.CircuitContext<PS>,
                    newOwnerId_0: Uint8Array): Promise<__compactRuntime.CircuitResults<PS, []>>;
  renounceOwnership(context: __compactRuntime.CircuitContext<PS>): Promise<__compactRuntime.CircuitResults<PS, []>>;
  assertOnlyOwner(context: __compactRuntime.CircuitContext<PS>): Promise<__compactRuntime.CircuitResults<PS, []>>;
  _computeOwnerCommitment(context: __compactRuntime.CircuitContext<PS>,
                          id_0: Uint8Array,
                          counter_0: bigint): Promise<__compactRuntime.CircuitResults<PS, Uint8Array>>;
  _computeOwnerId(context: __compactRuntime.CircuitContext<PS>,
                  pk_0: Either<ZswapCoinPublicKey, ContractAddress>,
                  nonce_0: Uint8Array): Promise<__compactRuntime.CircuitResults<PS, Uint8Array>>;
}

export type Ledger = {
  readonly _ownerCommitment: Uint8Array;
  readonly _counter: bigint;
  readonly _instanceSalt: Uint8Array;
}

export declare class Contract<PS = any, W extends Witnesses<PS> = Witnesses<PS>> {
  witnesses: W;
  circuits: Circuits<PS>;
  impureCircuits: ImpureCircuits<PS>;
  provableCircuits: ProvableCircuits<PS>;
  constructor(witnesses: W);
  initialState(context: __compactRuntime.ConstructorContext<PS>,
               ownerId_0: Uint8Array,
               instanceSalt_0: Uint8Array): Promise<__compactRuntime.ConstructorResult<PS>>;
}

export declare function ledger(state: __compactRuntime.StateValue | __compactRuntime.ChargedState): Ledger;
export declare const pureCircuits: PureCircuits;
export declare const expectedVk: Record<string, string>;
export declare const circuitSignatures: __compactRuntime.CircuitSignatures;
export declare const declaredInterfaces: __compactRuntime.DeclaredInterfaces;
