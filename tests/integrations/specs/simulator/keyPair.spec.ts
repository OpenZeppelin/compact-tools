import {
  ecMulGenerator,
  type JubjubPoint,
} from '@midnightntwrk/compact-runtime-v1';
import { ProofServer } from '@openzeppelin/compact-deployer/providers/proof-server';
import { defineSimulator } from '@openzeppelin/compact-simulator';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { testLogger } from '../../_harness/logger.ts';
import {
  LOCAL_NETWORK_ID,
  localNetworkConfig,
} from '../../_harness/network.ts';
import { requireArtifact, wipeDeployments } from '../../_harness/paths.ts';
import { deployLive, importFixture } from '../../_harness/simulator.ts';

/**
 * Spec: a circuit that computes a Jubjub point and takes none. The key
 * generator and the proof server must agree on enabling the Jubjub chip, on
 * the server of `local-env.yml` and on the one the deployer ships.
 */

const SECRET = 7n;

/** Deploys `KeyPair`, derives the key of `SECRET`, and reads it back. */
async function derivePublicKey(proofServer?: string): Promise<JubjubPoint> {
  const live = await deployLive<Record<string, never>>('KeyPair', 'CHARLIE', {
    privateStateId: 'key-pair-state',
    witnessImpls: {},
    proofServer,
  });
  // midnight-js finds no contract without a stored private state.
  await live.setPrivateState?.({});
  const artifact = await importFixture<
    { derivePublicKey: [secret: bigint] },
    { publicKey: JubjubPoint }
  >('KeyPair');
  const keyPair = await defineSimulator(artifact).create({
    backend: 'live',
    live,
  });

  await keyPair.derivePublicKey(SECRET);

  return (await keyPair.getPublicState()).publicKey;
}

describe('compact-simulator — live Jubjub point', () => {
  beforeAll(() => {
    requireArtifact('KeyPair');
    wipeDeployments();
  });

  afterAll(() => {
    wipeDeployments();
  });

  it('should store the public key of the secret', async () => {
    expect(await derivePublicKey()).toStrictEqual(ecMulGenerator(SECRET));
  });

  it('should prove on the server that `proof_server = "auto"` boots', async () => {
    const { indexer, indexerWS, node, nodeWS } = localNetworkConfig();
    await using server = await ProofServer.start({
      network: {
        network_id: LOCAL_NETWORK_ID,
        indexer,
        indexer_ws: indexerWS,
        node,
        node_ws: nodeWS,
        proof_server: 'auto',
      },
      logger: testLogger(),
    });

    expect(await derivePublicKey(server.url)).toStrictEqual(
      ecMulGenerator(SECRET),
    );
  });
});
