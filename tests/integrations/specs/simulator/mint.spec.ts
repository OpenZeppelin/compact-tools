import { randomBytes } from 'node:crypto';
import { rawTokenType } from '@midnightntwrk/ledger-v9';
import { syncWallet } from '@midnightntwrk/testkit-js';
import {
  defineSimulator,
  type LiveContext,
} from '@openzeppelin/compact-simulator';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { requireArtifact, wipeDeployments } from '../../_harness/paths.ts';
import { deployLive, importFixture } from '../../_harness/simulator.ts';
import { getSharedPool } from '../../_harness/walletPool.ts';

/**
 * Spec: a circuit that mints a shielded token to the caller. The proof server
 * proves the circuit and its Zswap output, and the wallet finds the coin.
 */

const ALIAS = 'CHARLIE';
const AMOUNT = 5n;

/** `pad(32, "integration:mint")` in `Mint.compact`. */
const DOMAIN = Buffer.alloc(32);
DOMAIN.write('integration:mint');

describe('compact-simulator — live shielded mint', () => {
  let live: LiveContext<Record<string, never>>;

  beforeAll(async () => {
    requireArtifact('Mint');
    wipeDeployments();
    live = await deployLive('Mint', ALIAS, {
      privateStateId: 'mint-state',
      witnessImpls: {},
    });
    // midnight-js finds no contract without a stored private state.
    await live.setPrivateState?.({});
  });

  afterAll(() => {
    wipeDeployments();
  });

  it('should credit the minted coin to the calling wallet', async () => {
    const { wallet } = await getSharedPool().signerFor(ALIAS);
    const token = rawTokenType(DOMAIN, live.contractAddress);
    const balance = async () =>
      (await syncWallet(wallet)).shielded.balances[token];
    const artifact = await importFixture<
      { mintToCaller: [amount: bigint, nonce: Uint8Array] },
      object
    >('Mint');
    const mint = await defineSimulator(artifact).create({
      backend: 'live',
      live,
    });
    expect(await balance()).toBeUndefined();

    await mint.mintToCaller(AMOUNT, randomBytes(32));

    await expect
      .poll(balance, { interval: 1_000, timeout: 60_000 })
      .toBe(AMOUNT);
  });
});
