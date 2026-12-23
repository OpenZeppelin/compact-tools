import {
  defineSimulator,
  type LiveContext,
} from '@openzeppelin/compact-simulator';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { requireArtifact, wipeDeployments } from '../../_harness/paths.ts';
import { deployLive, importFixture } from '../../_harness/simulator.ts';
import {
  type PrivateCounterState,
  PrivateCounterWitnesses,
} from '../../fixtures/witnesses/PrivateCounter.witness.ts';

/**
 * Spec: `createLiveContext` calls a circuit through midnight-js. The call is
 * proved, submitted and read back from the indexer.
 */

/** `[contracts.PrivateCounter].private_state_id` in `compact.toml`. */
const PRIVATE_STATE_ID = 'private-counter-state';

/** `fixtures/initstates/PrivateCounter.json`, the state the deploy seeds. */
const DELTA = 7n;

describe('compact-simulator — live circuit call', () => {
  let live: LiveContext<PrivateCounterState>;

  beforeAll(async () => {
    requireArtifact('PrivateCounter');
    wipeDeployments();
    live = await deployLive('PrivateCounter', 'CHARLIE', {
      privateStateId: PRIVATE_STATE_ID,
      witnessImpls: PrivateCounterWitnesses(),
    });
  });

  afterAll(() => {
    wipeDeployments();
  });

  it('should add the private delta to the public sum', async () => {
    const artifact = await importFixture<
      { applyDelta: [] },
      { publicSum: bigint }
    >('PrivateCounter');
    const PrivateCounter = defineSimulator(artifact, {
      witnesses: PrivateCounterWitnesses,
      privateState: (): PrivateCounterState => ({ delta: DELTA }),
    });
    const counter = await PrivateCounter.create({ backend: 'live', live });
    expect((await counter.getPublicState()).publicSum).toBe(0n);

    await counter.applyDelta();

    expect((await counter.getPublicState()).publicSum).toBe(DELTA);
  });
});
