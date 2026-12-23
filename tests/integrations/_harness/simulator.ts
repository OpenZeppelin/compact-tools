import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import type {
  CircuitContext,
  CircuitResults,
} from '@midnightntwrk/compact-runtime-v1';
import { httpClientProofProvider } from '@midnightntwrk/midnight-js-http-client-proof-provider';
import { indexerPublicDataProvider } from '@midnightntwrk/midnight-js-indexer-public-data-provider';
import { NodeZkConfigProvider } from '@midnightntwrk/midnight-js-node-zk-config-provider';
import {
  inMemoryPrivateStateProvider,
  syncWallet,
} from '@midnightntwrk/testkit-js';
import { Artifact } from '@openzeppelin/compact-deployer/loaders/artifact';
import {
  type ContractArtifact,
  createLiveContext,
  type LiveContext,
} from '@openzeppelin/compact-simulator';
import { deployFixture } from './deployer.ts';
import { localNetworkConfig } from './network.ts';
import { ARTIFACTS_DIR, type FixtureArtifact, ROOT_DIR } from './paths.ts';
import { getSharedPool, type PoolAlias } from './walletPool.ts';

/** `C` maps each circuit to its arguments, `L` is what `ledger()` reads. */
interface FixtureModule<C, L> extends ContractArtifact {
  Contract: new (
    witnesses: any,
  ) => InstanceType<ContractArtifact['Contract']> & {
    circuits: {
      [K in keyof C]: (
        context: CircuitContext<any>,
        ...args: C[K] extends unknown[] ? C[K] : never
      ) => Promise<CircuitResults<any, []>>;
    };
  };
  ledger: (state: any) => L;
}

/**
 * The compiled module of a fixture. Its types are written by the caller: the
 * artifacts are gitignored, so `yarn types` runs without them.
 */
export async function importFixture<C, L>(
  name: FixtureArtifact,
): Promise<FixtureModule<C, L>> {
  const entry = resolve(ARTIFACTS_DIR, name, 'contract/index.js');
  return await import(pathToFileURL(entry).href);
}

/**
 * Deploy `name` with the wallet at `alias` and return the live context whose
 * calls that wallet pays for, proved and submitted on the local stack.
 * `proofServer` is the URL of another proof server for those calls.
 */
export async function deployLive<P>(
  name: 'PrivateCounter' | 'Mint' | 'KeyPair',
  alias: PoolAlias,
  options: {
    privateStateId: string;
    witnessImpls: object;
    proofServer?: string;
  },
): Promise<LiveContext<P>> {
  const env = localNetworkConfig();
  const {
    privateStateId,
    witnessImpls,
    proofServer = env.proofServer,
  } = options;
  const privateStateProvider = inMemoryPrivateStateProvider<string, P>();
  const { address } = await deployFixture(name, alias, {
    privateStateProvider,
  });
  const wallet = await getSharedPool().signerFor(alias);
  await syncWallet(wallet.wallet);
  const { compiledContract, zkConfigPath } = await Artifact.load({
    rootDir: ROOT_DIR,
    artifactsDir: ARTIFACTS_DIR,
    artifact: name,
    contractName: name,
    witnessImpls,
  });
  const zkConfigProvider = new NodeZkConfigProvider(zkConfigPath);
  const publicDataProvider = indexerPublicDataProvider({
    queryURL: env.indexer,
    subscriptionURL: env.indexerWS,
  });
  const providers = {
    privateStateProvider,
    publicDataProvider,
    zkConfigProvider,
    proofProvider: httpClientProofProvider({
      url: proofServer,
      zkConfigProvider,
    }),
    walletProvider: wallet,
    midnightProvider: wallet,
    config: { networkId: env.networkId, ttlSeconds: 3600 },
  };
  return createLiveContext<P>({
    contractAddress: address,
    providersFor: () => providers,
    compiledContract,
    privateStateId,
    publicDataProvider,
    privateStateProvider,
  });
}
