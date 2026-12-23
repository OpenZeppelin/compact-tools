import { syncWallet } from '@midnightntwrk/testkit-js';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { localNetworkConfig } from '../../_harness/network.ts';
import {
  type PoolAlias,
  PREFUNDED_SLOTS,
  WalletPool,
} from '../../_harness/walletPool.ts';

/**
 * Spec: the dev-preset node funds every alias in `PREFUNDED_SLOTS` at genesis
 * except `DAVE`, so the pool can hand out wallets that pay for transactions
 * without needing the faucet.
 *
 * This is the property `compact-deploy`'s local resolution depends on: if
 * it breaks (e.g. a new node release changes the prefunded set), every
 * other spec will start failing with InsufficientFunds.
 *
 * Owns its own pool. Stopping the shared one here would leave every spec
 * that runs after this file to re-sync its wallets from genesis.
 */
describe('compact-deploy — prefunded wallet pool', () => {
  let pool: WalletPool;

  beforeAll(() => {
    pool = new WalletPool(localNetworkConfig());
  });

  afterAll(async () => {
    await pool.reset();
  });

  const dustOf = async (alias: PoolAlias): Promise<bigint> => {
    const { wallet } = await pool.signerFor(alias);
    return (await syncWallet(wallet)).dust.balance(new Date());
  };

  const aliases = Object.keys(PREFUNDED_SLOTS) as PoolAlias[];

  it.each(aliases)(
    'should build a synced wallet for %s',
    async (alias) => {
      const wallet = await pool.signerFor(alias);

      expect(wallet.getCoinPublicKey()).toMatch(/^[0-9a-f]+$/i);
      expect(wallet.getEncryptionPublicKey()).toMatch(/^[0-9a-f]+$/i);
    },
    180_000,
  );

  it.each(aliases.filter((alias) => alias !== 'DAVE'))(
    'should find dust in the wallet of %s',
    async (alias) => {
      expect(await dustOf(alias)).toBeGreaterThan(0n);
    },
  );

  it('should find no dust in the wallet of DAVE', async () => {
    expect(await dustOf('DAVE')).toBe(0n);
  });

  it('should return the same wallet instance for repeated `signerFor` calls', async () => {
    const a = await pool.signerFor('ALICE');
    const b = await pool.signerFor('ALICE');
    expect(a).toBe(b);
  });

  it('should produce distinct addresses for distinct aliases', async () => {
    const alice = await pool.signerFor('ALICE');
    const bob = await pool.signerFor('BOB');
    expect(alice.getCoinPublicKey()).not.toBe(bob.getCoinPublicKey());
  });
});
