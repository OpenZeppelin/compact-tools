// The engine's committed Counter contract and its pinned runtime install, reached by
// path so this spec needs no install of its own.
import { describe, expect, it } from 'vitest';
import {
  Contract,
  ledger,
} from '../../../../compact-engine/tests/fixtures/pin-0.21/contract/index.js';
import {
  createCircuitContext,
  createConstructorContext,
  dummyContractAddress,
} from '../../../../compact-engine/tests/fixtures/pin-0.21/node_modules/@midnight-ntwrk/compact-runtime/dist/index.js';

describe('Counter', () => {
  it('increments n once', async () => {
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
    expect(ledger(state).n).toBe(1n);
  });
});
