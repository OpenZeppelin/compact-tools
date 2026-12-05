import {
  createCircuitContext,
  createConstructorContext,
  dummyContractAddress,
} from '@midnight-ntwrk/compact-runtime';
import { Contract, ledger } from './contract/index.js';

const coinPublicKey = '00'.repeat(32);
const contract = new Contract({});
const { currentContractState } = await contract.initialState(
  createConstructorContext({}, coinPublicKey),
);
const { context } = await contract.circuits.inc(
  createCircuitContext({
    circuitId: 'inc',
    contractAddress: dummyContractAddress(),
    coinPublicKeyOrZswapState: coinPublicKey,
    contractState: currentContractState.data,
    privateState: {},
  }),
);
const { state } = context.callContext.currentQueryContext;
console.log(`n = ${ledger(state).n}`);
