import { afterEach, describe, expect, it } from 'vitest';
import {
  clearLiveBackend,
  defineSimulator,
  defineSimulators,
  type LiveBackendRequest,
  registerLiveBackend,
  simulator,
} from '../../src/index.js';
import * as Define from '../fixtures/artifacts/Define/contract/index.js';
import * as Flat from '../fixtures/artifacts/Flat/contract/index.js';
import * as Simple from '../fixtures/artifacts/Simple/contract/index.js';
import {
  CountPrivateState,
  CountWitnesses,
  SecretPrivateState,
  SecretWitnesses,
} from '../fixtures/sample-contracts/witnesses/DefineWitnesses.js';
import {
  FlatPrivateState,
  FlatWitnesses,
} from '../fixtures/sample-contracts/witnesses/FlatWitnesses.js';

const OWNER = new Uint8Array(32).fill(1);
const VALUES = [4n, 5n];
const ORIGIN = { x: 1n, y: 2n };

const {
  Define: DefineSimulator,
  Flat: FlatSimulator,
  Simple: SimpleSimulator,
} = defineSimulators({
  Define: simulator(Define, {
    witnesses: [CountWitnesses, SecretWitnesses],
    privateState: [CountPrivateState.generate, SecretPrivateState.generate],
  }),
  Flat: simulator(Flat, {
    witnesses: FlatWitnesses,
    privateState: FlatPrivateState.generate,
    extend: (sim) => ({
      lastValue: async (): Promise<bigint> =>
        (await sim.getPublicState())._last,
    }),
  }),
  Simple: simulator(Simple),
});

/** Captures the request `create` hands the live backend. */
async function liveRequest(
  create: () => Promise<unknown>,
): Promise<LiveBackendRequest | undefined> {
  const captured: { request?: LiveBackendRequest } = {};
  registerLiveBackend(async (req) => {
    captured.request = req;
    throw new Error('captured');
  });
  await expect(create()).rejects.toThrow('captured');
  clearLiveBackend();
  return captured.request;
}

describe('defineSimulators', () => {
  afterEach(() => clearLiveBackend());

  it('defines a class per entry, with the definition applied', async () => {
    const define = await DefineSimulator.create(OWNER, VALUES, ORIGIN);
    const flat = await FlatSimulator.create();
    const simple = await SimpleSimulator.create();

    await flat.setFromWitness();
    await simple.setVal(3n);

    expect(await define.storeSecret()).toBe(7n);
    expect(await flat.lastValue()).toBe(5n);
    expect(await simple.getVal()).toBe(3n);
  });

  it('runs each class like the one defineSimulator returns', async () => {
    const Single = defineSimulator(Define, {
      witnesses: [CountWitnesses, SecretWitnesses],
      privateState: [CountPrivateState.generate, SecretPrivateState.generate],
    });
    const one = await Single.create(OWNER, VALUES, ORIGIN);
    const many = await DefineSimulator.create(OWNER, VALUES, ORIGIN);

    expect(await many.getPublicState()).toEqual(await one.getPublicState());
    expect(await many.getPrivateState()).toEqual(await one.getPrivateState());
    expect(many).toBeInstanceOf(DefineSimulator);
  });

  it('passes each key to the live backend as the artifact name', async () => {
    const define = await liveRequest(() =>
      DefineSimulator.create(OWNER, VALUES, ORIGIN, { backend: 'live' }),
    );
    const simple = await liveRequest(() =>
      SimpleSimulator.create({ backend: 'live' }),
    );

    expect(define?.config.artifactName).toBe('Define');
    expect(simple?.config.artifactName).toBe('Simple');
  });

  it('rejects an entry that sets artifactName', () => {
    const entry = simulator(Simple, {
      // @ts-expect-error the key names the artifact.
      artifactName: 'Other',
    });

    expect(() => defineSimulators({ Simple: entry })).toThrow(
      'defineSimulators: "Simple" sets `artifactName`; the key names the artifact',
    );
  });

  it('rejects a value that is not a simulator entry', () => {
    expect(() =>
      // @ts-expect-error a class is not an entry.
      defineSimulators({ Simple: defineSimulator(Simple) }),
    ).toThrow(
      'defineSimulators: "Simple" must be a `simulator(artifact, definition?)` entry',
    );
  });
});
