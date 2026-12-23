import type * as __compactRuntime from '@midnightntwrk/compact-runtime-v1';

export type Secp256k1EcdsaSignature = { r: bigint; s: bigint };

export type Witnesses<PS> = {
}

export type ImpureCircuits<PS> = {
  verifyAndStore(context: __compactRuntime.CircuitContext<PS>,
                 msg_0: Uint8Array,
                 sig_0: Secp256k1EcdsaSignature,
                 pk_0: __compactRuntime.Secp256k1Point): Promise<__compactRuntime.CircuitResults<PS, boolean>>;
}

export type ProvableCircuits<PS> = {
  verifyAndStore(context: __compactRuntime.CircuitContext<PS>,
                 msg_0: Uint8Array,
                 sig_0: Secp256k1EcdsaSignature,
                 pk_0: __compactRuntime.Secp256k1Point): Promise<__compactRuntime.CircuitResults<PS, boolean>>;
}

export type PureCircuits = {
  verifyEthereum(msg_0: Uint8Array,
                 sig_0: Secp256k1EcdsaSignature,
                 pk_0: __compactRuntime.Secp256k1Point): boolean;
}

export type Circuits<PS> = {
  verifyEthereum(context: __compactRuntime.CircuitContext<PS>,
                 msg_0: Uint8Array,
                 sig_0: Secp256k1EcdsaSignature,
                 pk_0: __compactRuntime.Secp256k1Point): Promise<__compactRuntime.CircuitResults<PS, boolean>>;
  verifyAndStore(context: __compactRuntime.CircuitContext<PS>,
                 msg_0: Uint8Array,
                 sig_0: Secp256k1EcdsaSignature,
                 pk_0: __compactRuntime.Secp256k1Point): Promise<__compactRuntime.CircuitResults<PS, boolean>>;
}

export type Ledger = {
  readonly lastVerified: boolean;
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
