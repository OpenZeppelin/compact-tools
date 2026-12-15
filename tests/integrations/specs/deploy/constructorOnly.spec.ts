import { indexerPublicDataProvider } from '@midnight-ntwrk/midnight-js-indexer-public-data-provider';
import { ContractState } from '@midnightntwrk/ledger-v9';
import type { DeployResult } from '@openzeppelin/compact-deployer/deployer';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { deployFixture } from '../../_harness/deployer.ts';
import { localNetworkConfig } from '../../_harness/network.ts';
import { requireArtifact, wipeDeployments } from '../../_harness/paths.ts';

/**
 * Spec: a contract with no circuits deploys. Its artifact has no keys/ or
 * zkir/, and the chain holds it with no operations.
 */
describe('compact-deploy — ConstructorOnly deploys to local stack', () => {
  let result: DeployResult;

  beforeAll(async () => {
    requireArtifact('ConstructorOnly');
    wipeDeployments();
    result = await deployFixture('ConstructorOnly', 'DEPLOYER');
  });

  afterAll(() => {
    wipeDeployments();
  });

  it('should deploy in one transaction with no circuits', () => {
    expect(result).toMatchObject({
      contractName: 'ConstructorOnly',
      dryRun: false,
      fragments: 1,
      circuits: 0,
    });
    expect(result.blockHeight).toBeGreaterThan(0);
  });

  it('should leave a contract with no operations on chain', async () => {
    const env = localNetworkConfig();
    const read = await indexerPublicDataProvider({
      queryURL: env.indexer,
      subscriptionURL: env.indexerWS,
    }).queryContractState(result.address);
    if (read === null)
      throw new Error(`no contract state at ${result.address}`);

    const state = read.contractState.deserialize({ v9: ContractState });
    expect(state.operations()).toStrictEqual([]);
  });
});
