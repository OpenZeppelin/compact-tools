import {
  type ContractArtifact,
  type DefinedPrivateState,
  type DefinedSimulatorClass,
  type DefinedWitnesses,
  defineSimulator,
  type PositionalDefinition,
  type PositionalInput,
  type PreparedDefinition,
  type PreparedSimulatorClass,
  type WithoutDefinition,
} from './defineSimulator.js';

declare const simulatorClass: unique symbol;

/**
 * An artifact and its definition, for {@link defineSimulators}. `C` is the
 * class `defineSimulator` returns for them.
 */
export interface SimulatorEntry<C> {
  readonly artifact: ContractArtifact;
  readonly definition: object | undefined;
  /** Type only, never set. */
  readonly [simulatorClass]?: C;
}

/** The key names the artifact, so a definition cannot. */
type WithoutArtifactName = { artifactName?: never };

/** The entries `simulator` built. */
const created = new WeakSet<object>();

/**
 * Pairs an artifact with its definition for {@link defineSimulators}. Takes
 * what `defineSimulator` takes, except `artifactName`.
 */
export function simulator<
  A extends ContractArtifact,
  WS = undefined,
  PS = undefined,
  X = unknown,
  I extends readonly unknown[] = never,
  F = unknown,
>(
  artifact: A,
  definition: PreparedDefinition<A, WS, PS, X, I, F, 'definition'> &
    WithoutArtifactName,
): SimulatorEntry<
  PreparedSimulatorClass<
    A,
    DefinedPrivateState<PS>,
    DefinedWitnesses<A, WS, DefinedPrivateState<PS>>,
    X & F,
    I
  >
>;
export function simulator<
  A extends ContractArtifact,
  WS = undefined,
  PS = undefined,
  X = unknown,
  I extends readonly unknown[] = never,
  F = unknown,
>(
  artifact: A,
  definition: PreparedDefinition<A, WS, PS, X, I, F, 'prepare'> &
    WithoutArtifactName,
): SimulatorEntry<
  PreparedSimulatorClass<
    A,
    DefinedPrivateState<PS>,
    DefinedWitnesses<A, WS, DefinedPrivateState<PS>>,
    X & F,
    I
  >
>;
export function simulator<
  A extends ContractArtifact,
  WS = undefined,
  PS = undefined,
  X = unknown,
>(
  artifact: A,
  definition: PositionalDefinition<A, WS, PS, X> & WithoutArtifactName,
): SimulatorEntry<
  DefinedSimulatorClass<
    A,
    DefinedPrivateState<PS>,
    DefinedWitnesses<A, WS, DefinedPrivateState<PS>>,
    X,
    PositionalInput<
      A,
      DefinedPrivateState<PS>,
      DefinedWitnesses<A, WS, DefinedPrivateState<PS>>
    >
  >
>;
// Without a definition, apart for the reason `defineSimulator` gives.
export function simulator<
  A extends ContractArtifact,
  WS = undefined,
  PS = undefined,
  X = unknown,
>(
  artifact: A & WithoutDefinition<A>,
): SimulatorEntry<
  DefinedSimulatorClass<
    A,
    DefinedPrivateState<PS>,
    DefinedWitnesses<A, WS, DefinedPrivateState<PS>>,
    X,
    PositionalInput<
      A,
      DefinedPrivateState<PS>,
      DefinedWitnesses<A, WS, DefinedPrivateState<PS>>
    >
  >
>;
export function simulator(
  artifact: ContractArtifact,
  definition?: object,
): SimulatorEntry<unknown> {
  const entry = { artifact, definition };
  created.add(entry);
  return entry;
}

/** The classes {@link defineSimulators} returns, under the entries' keys. */
export type DefinedSimulators<E> = {
  [K in keyof E]: E[K] extends SimulatorEntry<infer C> ? C : never;
};

/**
 * Defines one simulator class per entry. Each key is the entry's
 * `artifactName`, and each class has the type `defineSimulator` gives it.
 *
 * @example
 * const { MockOwnable: OwnableSimulator } = defineSimulators({
 *   MockOwnable: simulator(MockOwnable, {
 *     witnesses: OwnableWitnesses,
 *     privateState: OwnablePrivateState.generate,
 *   }),
 *   MockOwnableCaller: simulator(MockOwnableCaller),
 * });
 * type OwnableSimulator = InstanceType<typeof OwnableSimulator>;
 */
export function defineSimulators<
  E extends Record<string, SimulatorEntry<unknown>>,
>(entries: E): DefinedSimulators<E>;
export function defineSimulators(
  input: Record<string, SimulatorEntry<unknown>>,
): Record<string, unknown> {
  const classes: Record<string, unknown> = {};
  for (const [artifactName, entry] of Object.entries(input)) {
    if (!created.has(entry)) {
      throw new Error(
        `defineSimulators: "${artifactName}" must be a \`simulator(artifact, definition?)\` entry`,
      );
    }
    if (entry.definition && 'artifactName' in entry.definition) {
      throw new Error(
        `defineSimulators: "${artifactName}" sets \`artifactName\`; the key names the artifact`,
      );
    }
    classes[artifactName] = defineSimulator(
      entry.artifact as never,
      {
        ...entry.definition,
        artifactName,
      } as never,
    );
  }
  return classes;
}
