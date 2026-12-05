// Exit-test driver: one transcript line per step, identical under Node and the engine.
// Absorbs the three createCircuitContext shapes (runtime 0.16, 0.19, 0.21).

const TIME_S = 1767225600;
const hex = (bytes) =>
  Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
const line = (step, value) => console.log(JSON.stringify({ step, value }));

const circuitContext = (rt, circuitId, address, state) => {
  const coinPk = '00'.repeat(32);
  const minor = Number(rt.versionString.split('.')[1]);
  if (minor >= 21) {
    return rt.createCircuitContext({
      circuitId,
      contractAddress: address,
      coinPublicKeyOrZswapState: coinPk,
      contractState: state,
      privateState: {},
      time: TIME_S,
    });
  }
  if (minor >= 19) {
    return rt.createCircuitContext(
      circuitId,
      address,
      coinPk,
      state,
      {},
      undefined,
      undefined,
      undefined,
      TIME_S,
    );
  }
  return rt.createCircuitContext(
    address,
    coinPk,
    state,
    {},
    undefined,
    undefined,
    TIME_S,
  );
};

const queryState = (context) =>
  (context.callContext ?? context).currentQueryContext.state;

export async function run(rt, compiled) {
  Date.now = () => TIME_S * 1000;
  const contract = new compiled.Contract({});
  const init = await contract.initialState(
    rt.createConstructorContext({}, '00'.repeat(32)),
  );
  const state = init.currentContractState;
  line('runtime', rt.versionString);
  line('constructor.n', String(compiled.ledger(state.data).n));
  line('constructor.state', hex(state.serialize()));
  const address = rt.dummyContractAddress();
  line('address', String(address));
  const first = await contract.circuits.incOnce(
    circuitContext(rt, 'incOnce', address, state.data),
  );
  const afterFirst = queryState(first.context);
  line('incOnce.n', String(compiled.ledger(afterFirst).n));
  try {
    await contract.circuits.incOnce(
      circuitContext(rt, 'incOnce', address, afterFirst),
    );
    line('incOnce.again', 'no error');
  } catch (error) {
    line('incOnce.again', `${error.name}: ${error.message}`);
  }
  const second = await contract.circuits.inc(
    circuitContext(rt, 'inc', address, afterFirst),
  );
  line('inc.n', String(compiled.ledger(queryState(second.context)).n));
  line('random.calls', String(globalThis.randomCalls));
}
