// Leaves the contract's failed assert uncaught, so its frames reach the error.
import * as rt from '@midnightntwrk/compact-runtime-v1';
import * as compiled from './contract/index.js';

const context = (state) =>
  rt.createCircuitContext({
    circuitId: 'incOnce',
    contractAddress: rt.dummyContractAddress(),
    coinPublicKeyOrZswapState: '00'.repeat(32),
    contractState: state,
    privateState: {},
    time: 1767225600,
  });
const contract = new compiled.Contract({});
const init = await contract.initialState(
  rt.createConstructorContext({}, '00'.repeat(32)),
);
const first = await contract.circuits.incOnce(
  context(init.currentContractState.data),
);
await contract.circuits.incOnce(
  context(first.context.callContext.currentQueryContext.state),
);
