/**
 * Type-level guard for `defineSimulators`: each class has the type
 * `defineSimulator` gives the same artifact and definition.
 *
 * Exports nothing and is imported by nothing. The build config excludes
 * `*.type-test.ts` from emit; `yarn types` compiles it.
 */
import type {
  CircuitContext,
  WitnessContext,
} from '@midnight-ntwrk/compact-runtime';
import {
  defineSimulator,
  type PrivateStateAccess,
} from './factory/defineSimulator.js';
import { defineSimulators, simulator } from './factory/defineSimulators.js';

type Ctx = CircuitContext<unknown>;
type Res<R> = Promise<{ result: R; context: Ctx }>;

type Impure = {
  mint: (ctx: Ctx, amount: bigint) => Res<[]>;
  balance: (ctx: Ctx) => Res<bigint>;
};

type Pure = {
  hash: (ctx: Ctx, x: bigint) => Res<bigint>;
  name: (ctx: Ctx) => Res<bigint>;
};

type Ledger = { counter: bigint };

type Witnesses<PS> = {
  wit_count(context: WitnessContext<Ledger, PS>): [PS, bigint];
  wit_secret(context: WitnessContext<Ledger, PS>): [PS, Uint8Array];
};

declare class SyntheticContract<
  PS = any,
  W extends Witnesses<PS> = Witnesses<PS>,
> {
  witnesses: W;
  circuits: Impure & Pure;
  impureCircuits: Impure;
  constructor(witnesses: W);
  initialState(
    ctx: unknown,
    owner: Uint8Array,
    values: bigint[],
  ): Promise<never>;
}

declare const artifact: {
  Contract: typeof SyntheticContract;
  ledger: (state: unknown) => Ledger;
  pureCircuits: { hash(x: bigint): bigint; name(): bigint; then(): bigint };
};

/** A contract without witnesses. */
declare const stateless: {
  Contract: new (witnesses: unknown) => SyntheticContract;
  ledger: (state: unknown) => Ledger;
  pureCircuits: { hash(x: bigint): bigint; name(): bigint };
};

type ModuleState = { count: bigint };
type AuthState = { secret: Uint8Array };

// Parts typed on their own slice, as module and authenticator files write them.
declare const moduleWitnesses: <L>() => {
  wit_count(context: WitnessContext<L, ModuleState>): [ModuleState, bigint];
};
declare const authWitnesses: <L>() => {
  wit_secret(context: WitnessContext<L, AuthState>): [AuthState, Uint8Array];
};
declare const moduleState: () => ModuleState;
declare const authState: () => AuthState;

type BundledState = ModuleState & AuthState;

/** One factory over the whole state. */
declare const bundledWitnesses: <L>() => {
  wit_count(context: WitnessContext<L, BundledState>): [BundledState, bigint];
  wit_secret(
    context: WitnessContext<L, BundledState>,
  ): [BundledState, Uint8Array];
};
declare const bundledState: () => BundledState;

type Equal<X, Y> =
  (<T>() => T extends X ? 1 : 2) extends <T>() => T extends Y ? 1 : 2
    ? true
    : false;
declare function same<T extends true>(): T;

const stateHelpers = (sim: PrivateStateAccess<ModuleState>) => ({
  privateState: {
    bump: (count: bigint): Promise<ModuleState> =>
      sim.updatePrivateState({ count }),
  },
});

// Generic over a circuit argument: `C` is inferred from `sim`.
const mintHelpers = <C>(
  sim: PrivateStateAccess<BundledState> & { mint(amount: C): Promise<[]> },
) => ({
  mintTwice: async (amount: C): Promise<void> => {
    await sim.mint(amount);
    await sim.mint(amount);
  },
});

const one = {
  Parts: defineSimulator(artifact, {
    witnesses: [moduleWitnesses, authWitnesses],
    privateState: [moduleState, authState],
  }),
  Stateless: defineSimulator(stateless),
  Inline: defineSimulator(artifact, {
    witnesses: bundledWitnesses,
    privateState: bundledState,
    extend: (sim) => ({
      hash: (x: bigint): bigint => artifact.pureCircuits.hash(x),
      count: async (): Promise<bigint> => (await sim.getPrivateState()).count,
    }),
  }),
  Helpers: defineSimulator(stateless, {
    privateState: moduleState,
    extend: stateHelpers,
  }),
  Generic: defineSimulator(artifact, {
    witnesses: bundledWitnesses,
    privateState: bundledState,
    extend: mintHelpers,
  }),
  Prepared: defineSimulator(artifact, {
    witnesses: bundledWitnesses,
    privateState: bundledState,
    prepare: (input: { owner: Uint8Array; wallet?: string }) => ({
      args: [input.owner, [1n]],
      fields: { wallet: input.wallet ?? 'fresh' },
    }),
  }),
  PreparedWitnesses: defineSimulator(artifact, {
    privateState: bundledState,
    prepare: () => ({
      args: [new Uint8Array(32), [1n] as bigint[]] as const,
      options: { witnesses: bundledWitnesses() },
    }),
  }),
};

const many = defineSimulators({
  Parts: simulator(artifact, {
    witnesses: [moduleWitnesses, authWitnesses],
    privateState: [moduleState, authState],
  }),
  Stateless: simulator(stateless),
  Inline: simulator(artifact, {
    witnesses: bundledWitnesses,
    privateState: bundledState,
    extend: (sim) => ({
      hash: (x: bigint): bigint => artifact.pureCircuits.hash(x),
      count: async (): Promise<bigint> => (await sim.getPrivateState()).count,
    }),
  }),
  Helpers: simulator(stateless, {
    privateState: moduleState,
    extend: stateHelpers,
  }),
  Generic: simulator(artifact, {
    witnesses: bundledWitnesses,
    privateState: bundledState,
    extend: mintHelpers,
  }),
  Prepared: simulator(artifact, {
    witnesses: bundledWitnesses,
    privateState: bundledState,
    prepare: (input: { owner: Uint8Array; wallet?: string }) => ({
      args: [input.owner, [1n]],
      fields: { wallet: input.wallet ?? 'fresh' },
    }),
  }),
  PreparedWitnesses: simulator(artifact, {
    privateState: bundledState,
    prepare: () => ({
      args: [new Uint8Array(32), [1n] as bigint[]] as const,
      options: { witnesses: bundledWitnesses() },
    }),
  }),
});

same<Equal<typeof many.Parts, typeof one.Parts>>();
same<Equal<typeof many.Stateless, typeof one.Stateless>>();
same<Equal<typeof many.Inline, typeof one.Inline>>();
same<Equal<typeof many.Helpers, typeof one.Helpers>>();
same<Equal<typeof many.Generic, typeof one.Generic>>();
same<Equal<typeof many.Prepared, typeof one.Prepared>>();
same<Equal<typeof many.PreparedWitnesses, typeof one.PreparedWitnesses>>();
same<Equal<keyof typeof many, keyof typeof one>>();

// Renamed on destructuring, the class still names the instance type.
const { Parts: PartsSimulator, Generic: GenericSimulator } = many;
type PartsSimulator = InstanceType<typeof PartsSimulator>;

async function _destructured(): Promise<void> {
  const sim: PartsSimulator = await PartsSimulator.create(new Uint8Array(32), [
    1n,
  ]);
  await sim.mint(1n);
  const minter = await GenericSimulator.create(new Uint8Array(32), [1n]);
  await minter.mintTwice(1n);

  // @ts-expect-error wrong constructor argument type.
  await PartsSimulator.create(new Uint8Array(32), 1n);
  // @ts-expect-error `C` is the circuit's argument type.
  await minter.mintTwice('1');
}

// The checks `defineSimulator` makes hold per entry.

defineSimulators({
  // @ts-expect-error a contract with witnesses needs a definition.
  Bare: simulator(artifact),
});

defineSimulators({
  Missing: simulator(artifact, {
    // @ts-expect-error `wit_secret` is missing.
    witnesses: [moduleWitnesses],
    privateState: [moduleState, authState],
  }),
});

defineSimulators({
  Mismatch: simulator(stateless, {
    privateState: authState,
    // @ts-expect-error a helper typed for another private state.
    extend: stateHelpers,
  }),
});

defineSimulators({
  Named: simulator(stateless, {
    // @ts-expect-error the key names the artifact.
    artifactName: 'Named',
  }),
});

defineSimulators({
  // @ts-expect-error an entry comes from `simulator`.
  Class: defineSimulator(stateless),
});

void _destructured;
