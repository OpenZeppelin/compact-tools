// The test tree: built while the spec loads, then run in declaration order. Every
// result leaves through the internal ops as soon as it is known.
import { diffKey, display, formatTitle } from 'compact-test/internal/format';

const internal = globalThis[Symbol.for('compact-test.internal')];
const ErrorCtor = Error;
const TypeErrorCtor = TypeError;
const ProxyCtor = Proxy;
const PromiseCtor = Promise;
const promiseResolve = Promise.resolve.bind(Promise);
const RegExpCtor = RegExp;
const StringCtor = String;
const defineProperty = Object.defineProperty;
const hasOwn = Object.hasOwn;
const ownKeys = Reflect.ownKeys;
const objectKeys = Object.keys;
const getPrototypeOf = Object.getPrototypeOf;
const isArray = Array.isArray;
const NumberIsFinite = Number.isFinite;
const setTimer = setTimeout;
const clearTimer = clearTimeout;
const setImmediateFn = setImmediate;

/** `setTimeout`'s largest delay. */
const MAX_TIMEOUT = 2147483647;

const state = {
  step: 'idle',
  options: null,
  pattern: null,
  root: null,
  stack: [],
  tests: [],
  describes: 0,
  hasOnly: false,
  /** Where `.rejects` and `.resolves` assertions are recorded; null between tests. */
  tracked: null,
  /** Assertions created with no test or hook running. */
  loose: [],
};

/**
 * Records an asynchronous assertion: `settled` resolves to `{ ok, error }`, `awaited`
 * turns true once its result is read. Each one is checked when its test or hook ends.
 */
export function track(record) {
  if (state.tracked === null) {
    state.loose.push(record);
  } else {
    state.tracked.push(record);
  }
}

const testStarts = [];

/** Registers `fn` to run before each running test's `beforeEach` hooks. */
export function beforeEveryTest(fn) {
  testStarts.push(fn);
}

/** The argument a test function receives; vitest's context is not supported. */
const context = new ProxyCtor(
  {},
  {
    get(_target, key) {
      if (key === 'then') return undefined;
      const read = StringCtor(key);
      const message = `compact-test: the test context is not supported (read '${read}')`;
      throw new ErrorCtor(message);
    },
  },
);

function isObjectLike(value) {
  if (value === null) return false;
  return typeof value === 'object' || typeof value === 'function';
}

function isThenable(value) {
  return isObjectLike(value) && typeof value.then === 'function';
}

function newSuite(name, parent, mode, timeout) {
  return {
    kind: 'suite',
    name,
    parent,
    mode,
    timeout,
    children: [],
    beforeAll: [],
    afterAll: [],
    beforeEach: [],
    afterEach: [],
    returnedPromise: false,
    empty: false,
  };
}

function current() {
  const depth = state.stack.length;
  return depth === 0 ? state.root : state.stack[depth - 1];
}

function collecting(api) {
  if (state.step !== 'collect') {
    const message = `compact-test: ${api} cannot be called while tests run`;
    throw new ErrorCtor(message);
  }
}

function nameOf(api, name) {
  if (typeof name === 'string') return name;
  if (typeof name === 'function') return StringCtor(name.name);
  const message = `compact-test: ${api} needs a name, a string or a function`;
  throw new TypeErrorCtor(message);
}

/** A timeout must be a number of milliseconds `setTimeout` accepts. */
function checkTimeout(what, timeout) {
  if (timeout === undefined) return;
  const valid = typeof timeout === 'number' && NumberIsFinite(timeout);
  if (valid && timeout >= 1 && timeout <= MAX_TIMEOUT) return;
  const shown =
    typeof timeout === 'number' ? StringCtor(timeout) : display(timeout);
  const message = `compact-test: the timeout of ${what} must be 1 to ${MAX_TIMEOUT} ms, got ${shown}`;
  throw new TypeErrorCtor(message);
}

/**
 * `(fn)`, `(fn, timeout)` or `({ timeout }, fn)`. Options after the function throw, as
 * in vitest. Any option key but `timeout`, own or inherited, throws: ignoring `fails`
 * or `skip` would change a verdict.
 */
function parseArgs(api, first, second) {
  const optionsFirst = first !== null && typeof first === 'object';
  const fn = optionsFirst ? second : first;
  const options = optionsFirst ? first : second;
  if (fn !== undefined && typeof fn !== 'function') {
    throw new TypeErrorCtor(`compact-test: ${api} expects a function`);
  }
  if (typeof options === 'number') return { fn, timeout: options };
  if (options === undefined) return { fn, timeout: undefined };
  if (!optionsFirst && options !== null && typeof options === 'object') {
    const message = `compact-test: ${api}(name, fn, options) is not supported; pass options as the second argument`;
    throw new TypeErrorCtor(message);
  }
  if (options !== null && typeof options === 'object') {
    const keys = ownKeys(options);
    for (let at = getPrototypeOf(options); at; at = getPrototypeOf(at)) {
      keys.push(...objectKeys(at));
    }
    for (const key of keys) {
      if (key === 'timeout') continue;
      const message = `compact-test: test option '${StringCtor(key)}' is not supported`;
      throw new ErrorCtor(message);
    }
    return { fn, timeout: options.timeout };
  }
  const message = `compact-test: ${api} expects a timeout or an options object`;
  throw new TypeErrorCtor(message);
}

function addSuite(mode, name, first, second) {
  collecting('describe');
  const title = nameOf('describe', name);
  const { fn, timeout } = parseArgs('describe', first, second);
  checkTimeout(`describe("${title}")`, timeout);
  if (mode === 'only') state.hasOnly = true;
  const parent = current();
  const suite = newSuite(title, parent, mode, timeout ?? parent.timeout);
  parent.children.push(suite);
  state.describes += 1;
  if (fn === undefined) return;
  state.stack.push(suite);
  let value;
  try {
    value = fn();
  } finally {
    state.stack.pop();
  }
  if (isThenable(value)) {
    suite.returnedPromise = true;
    value.then(undefined, () => {});
  }
}

function addTest(mode, name, first, second) {
  collecting('it');
  const title = nameOf('it', name);
  const { fn, timeout } = parseArgs('it', first, second);
  checkTimeout(`"${title}"`, timeout);
  if (mode === 'only') state.hasOnly = true;
  const parent = current();
  const entry = {
    kind: 'test',
    id: state.tests.length,
    title,
    fn,
    suite: parent,
    // A `.only` with no function fails when run: as `todo` it would hide from the CI guard.
    mode: fn === undefined && mode !== 'only' ? 'todo' : mode,
    timeout: timeout ?? parent.timeout,
    status: 'run',
  };
  state.tests.push(entry);
  parent.children.push(entry);
}

function addHook(kind, fn, timeout) {
  collecting(kind);
  if (typeof fn !== 'function') {
    throw new TypeErrorCtor(`compact-test: ${kind} expects a function`);
  }
  checkTimeout(kind, timeout);
  current()[kind].push({ fn, timeout });
}

function unsupported(name) {
  return () => {
    throw new ErrorCtor(`compact-test: ${name} is not supported`);
  };
}

/** `table.each(rows)(name, fn)`: one suite or test per row. */
function eachOf(api, add, mode, table) {
  if (!isArray(table) || hasOwn(table, 'raw')) {
    const message = `compact-test: ${api}.each supports an array of rows only`;
    throw new TypeErrorCtor(message);
  }
  return (name, first, second) => {
    const template = nameOf(api, name);
    const { fn, timeout } = parseArgs(api, first, second);
    for (let index = 0; index < table.length; index += 1) {
      const row = table[index];
      const args = isArray(row) ? row : [row];
      const title = formatTitle(template, args, index);
      const body = fn === undefined ? undefined : () => fn(...args);
      add(mode, title, { timeout }, body);
    }
  };
}

/**
 * `describe` or `it` in one mode, with the modifiers that lead to the others. `.only`
 * anywhere in the chain wins over `skip` and `todo`, as in vitest.
 */
function makeApi(api, add, mode, only = false) {
  const effective = only ? 'only' : mode;
  const call = (name, first, second) => add(effective, name, first, second);
  const next = {
    skip: () => makeApi(api, add, 'skip', only),
    only: () => makeApi(api, add, mode, true),
    todo: () => makeApi(api, add, 'todo', only),
  };
  for (const key of ['skip', 'only', 'todo']) {
    defineProperty(call, key, { get: next[key] });
  }
  call.skipIf = (condition) =>
    makeApi(api, add, condition ? 'skip' : mode, only);
  call.runIf = (condition) =>
    makeApi(api, add, condition ? mode : 'skip', only);
  call.each = (table) => eachOf(api, add, effective, table);
  for (const key of ['concurrent', 'sequential', 'fails', 'extend', 'for']) {
    call[key] = unsupported(`${api}.${key}`);
  }
  return call;
}

export const describe = makeApi('describe', addSuite, 'run');
export const it = makeApi('it', addTest, 'run');
export const test = it;

export function beforeAll(fn, timeout) {
  addHook('beforeAll', fn, timeout);
}

export function afterAll(fn, timeout) {
  addHook('afterAll', fn, timeout);
}

export function beforeEach(fn, timeout) {
  addHook('beforeEach', fn, timeout);
}

export function afterEach(fn, timeout) {
  addHook('afterEach', fn, timeout);
}

/** The names of `suite` and its ancestors, outermost first, the file excluded. */
function pathOf(suite) {
  const names = [];
  for (let at = suite; at?.parent; at = at.parent) names.unshift(at.name);
  return names;
}

/** A thrown value as the ops carry it. Each field is read on its own: any may throw. */
export function toPayload(error) {
  const payload = { name: 'Error', message: '', stack: null, diff: null };
  if (!isObjectLike(error)) {
    const plain = typeof error === 'string' && error !== '';
    payload.message = plain ? error : display(error);
    return payload;
  }
  try {
    const name = error.name;
    if (typeof name === 'string' && name !== '') payload.name = name;
  } catch {}
  try {
    const message = error.message;
    payload.message = typeof message === 'string' ? message : display(error);
  } catch {
    payload.message = display(error);
  }
  try {
    const stack = error.stack;
    if (typeof stack === 'string') payload.stack = stack;
  } catch {}
  try {
    const diff = error[diffKey];
    if (typeof diff === 'string') payload.diff = diff;
  } catch {}
  return payload;
}

function reportSuiteError(suite, error) {
  internal.suiteError({
    kind: 'suite',
    suite: pathOf(suite),
    error: toPayload(error),
  });
}

/**
 * Starts collecting a spec file into a fresh tree. A test name pattern compiles here,
 * before the spec is imported, so an invalid one runs no spec code.
 */
export function begin(options) {
  state.options = options;
  state.pattern = null;
  state.root = newSuite('', null, 'run', undefined);
  state.stack = [];
  state.tests = [];
  state.describes = 0;
  state.hasOnly = false;
  state.tracked = null;
  state.loose = [];
  state.step = 'collect';
  if (typeof options.namePattern === 'string') {
    state.pattern = new RegExpCtor(options.namePattern);
  }
}

/** The spec failed to load: no test of it is reported. */
export function loadFailed(error) {
  state.step = 'done';
  internal.suiteError({ kind: 'load', suite: [], error: toPayload(error) });
}

function countTests(suite) {
  let count = 0;
  for (const child of suite.children) {
    count += child.kind === 'test' ? 1 : countTests(child);
  }
  if (suite.parent !== null && count === 0 && suite.mode !== 'todo') {
    suite.empty = true;
  }
  return count;
}

/**
 * Whether a test runs. Its own todo or skip wins, else the nearest skipped or todo
 * describe decides; skip wins over only at any depth, `.only` limits its own file, and
 * the name pattern applies on top. Under CI a `.only` test fails without running.
 */
function statusOf(entry) {
  if (entry.mode === 'todo') return 'todo';
  let hidden = entry.mode === 'skip' ? 'skip' : null;
  let only = entry.mode === 'only';
  for (let at = entry.suite; at !== null; at = at.parent) {
    if (hidden === null && (at.mode === 'skip' || at.mode === 'todo')) {
      hidden = at.mode;
    }
    if (at.mode === 'only') only = true;
  }
  if (hidden === 'todo' && entry.mode === 'run') return 'todo';
  if (hidden !== null) return 'skip';
  if (state.hasOnly && !only) return 'skip';
  // Under CI a `.only` fails even when `-t` leaves it out, as vitest does.
  if (only && state.options.ci) return 'only-under-ci';
  if (state.pattern !== null) {
    const name = [...pathOf(entry.suite), entry.title].join(' > ');
    if (!state.pattern.test(name)) return 'skip';
  }
  return 'run';
}

/** Ends collection and sends the plan: every test, in declaration order. */
export function finish() {
  state.step = 'planned';
  countTests(state.root);
  for (const entry of state.tests) entry.status = statusOf(entry);
  const tests = state.tests.map((entry) => ({
    ancestors: pathOf(entry.suite),
    title: entry.title,
  }));
  internal.plan({ tests, describes: state.describes });
  if (state.root.children.length === 0) {
    const file = state.options.relative;
    const error = new ErrorCtor(`No test suite found in file ${file}`);
    reportSuiteError(state.root, error);
  }
}

/** Resolves after one immediate: one turn of the event loop. */
function nextTurn() {
  return new PromiseCtor((resolve) => {
    setImmediateFn(resolve);
  });
}

function timeoutError(timeout, hook) {
  const what = hook ? 'Hook' : 'Test';
  const error = new ErrorCtor(`${what} timed out in ${timeout}ms.`);
  error.name = hook ? 'HookTimeoutError' : 'TestTimeoutError';
  return error;
}

/**
 * Settles with the outcome of `value`, or a timeout error after `timeout` ms. A handler
 * stays attached, so a late rejection is never reported as unhandled.
 */
function race(value, timeout, hook) {
  return new PromiseCtor((resolve) => {
    const timer = setTimer(() => {
      resolve({
        ok: false,
        error: timeoutError(timeout, hook),
        timedOut: true,
      });
    }, timeout);
    const settle = (outcome) => {
      clearTimer(timer);
      resolve(outcome);
    };
    promiseResolve(value).then(
      (result) => settle({ ok: true, value: result }),
      (error) => settle({ ok: false, error }),
    );
  });
}

/**
 * Calls a test body or hook under its timeout. The elapsed time comes from Rust, so a
 * spec that stubs the clock neither trips nor hides a timeout.
 */
async function invoke(fn, args, testId, timeout, hook) {
  internal.enter(testId, timeout, hook);
  let outcome;
  try {
    const value = fn(...args);
    if (isThenable(value)) {
      outcome = await race(value, timeout, hook);
    } else {
      outcome = { ok: true, value };
    }
  } catch (error) {
    outcome = { ok: false, error };
  }
  // The engine reports a timer's exception after the timers due with it have run, and a
  // floating rejection after the microtasks. One turn lets both arrive while this test
  // is still the one they are attributed to.
  await nextTurn();
  const elapsed = internal.leave();
  if (outcome.ok && elapsed > timeout) {
    outcome = { ok: false, error: timeoutError(timeout, hook), timedOut: true };
  }
  outcome.elapsed = elapsed;
  return outcome;
}

/**
 * Waits for every recorded assertion. One never awaited fails with its own error if it
 * failed, else with vitest's "not awaited" error; an awaited one already reached the code
 * that awaited it.
 */
async function settleTracked(records) {
  let unawaited = null;
  for (let index = 0; index < records.length; index += 1) {
    const record = records[index];
    const result = await record.settled;
    if (!record.awaited) {
      if (!result.ok) throw result.error;
      if (unawaited === null) unawaited = record;
    }
  }
  if (unawaited !== null) {
    const text = unawaited.text;
    const message = `Promise returned by \`${text}\` was not awaited. This assertion is asynchronous and must be awaited; otherwise, it is not guaranteed to complete before the test finishes:\n\nawait ${text}\n`;
    throw new ErrorCtor(message);
  }
}

/** Settles `records` under `timeout`; the first error fails only a test that passed. */
async function drain(records, testId, timeout, failures) {
  if (records.length === 0) return;
  const args = [records];
  const outcome = await invoke(settleTracked, args, testId, timeout, false);
  if (!outcome.ok && failures.length === 0) failures.push(outcome.error);
}

function callHook(hook, testId) {
  const timeout = hook.timeout ?? state.options.hookTimeout;
  return invoke(hook.fn, [], testId, timeout, true);
}

/**
 * Whether an empty `describe` still runs to report itself: no skip or todo above it, and
 * under a `.only` when its file has one.
 */
function emptyRuns(suite) {
  let only = false;
  for (let at = suite; at !== null; at = at.parent) {
    if (at.mode === 'skip' || at.mode === 'todo') return false;
    if (at.mode === 'only') only = true;
  }
  return only || !state.hasOnly;
}

/** Whether `suite` holds a test that runs or an empty `describe` that reports. */
function hasRunnable(suite) {
  for (const child of suite.children) {
    if (child.kind === 'test') {
      if (child.status === 'run') return true;
    } else if ((child.empty && emptyRuns(child)) || hasRunnable(child)) {
      return true;
    }
  }
  return false;
}

function report(entry, status, failures, duration) {
  internal.result({
    id: entry.id,
    status,
    duration,
    failures: failures.map(toPayload),
  });
}

/** Reports a test that does not run: skipped, todo, or a `.only` under CI. */
function reportNotRun(entry, skipped) {
  if (entry.status === 'todo') {
    report(entry, 'todo', [], 0);
  } else if (entry.status === 'only-under-ci' && !skipped) {
    const message = '[compact-test] Unexpected .only modifier. Remove it';
    report(entry, 'failed', [new ErrorCtor(message)], 0);
  } else {
    report(entry, 'skipped', [], 0);
  }
}

/** Reports every test under `suite` as not run; `skipped` overrides a CI `.only`. */
function reportSuiteNotRun(suite, skipped) {
  for (const child of suite.children) {
    if (child.kind === 'suite') {
      reportSuiteNotRun(child, skipped);
    } else {
      reportNotRun(child, skipped);
    }
  }
}

async function runCleanups(cleanups, testId, failures) {
  for (const cleanup of cleanups.slice().reverse()) {
    const outcome = await callHook({ fn: cleanup }, testId);
    if (!outcome.ok) failures.push(outcome.error);
  }
}

async function runBeforeEach(entry, chain, failures, cleanups) {
  for (const suite of chain) {
    for (const hook of suite.beforeEach) {
      const outcome = await callHook(hook, entry.id);
      if (!outcome.ok) {
        failures.push(outcome.error);
        return;
      }
      if (typeof outcome.value === 'function') {
        cleanups.push(outcome.value);
      }
    }
  }
}

/** The body of a `.only` declared with no function. */
function missingFunction() {
  throw new ErrorCtor('Test function is not found');
}

async function runTest(entry, chain) {
  if (entry.status !== 'run') {
    reportNotRun(entry, false);
    return;
  }
  const failures = [];
  const cleanups = [];
  const timeout = entry.timeout ?? state.options.testTimeout;
  let duration = 0;
  state.tracked = [];
  for (const start of testStarts) start();
  await runBeforeEach(entry, chain, failures, cleanups);
  if (failures.length === 0) {
    const fn = entry.fn ?? missingFunction;
    const outcome = await invoke(fn, [context], entry.id, timeout, false);
    duration = outcome.elapsed;
    if (!outcome.ok) failures.push(outcome.error);
  }
  await drain(state.tracked, entry.id, timeout, failures);
  state.tracked = [];
  for (const suite of chain.slice().reverse()) {
    for (const hook of suite.afterEach.slice().reverse()) {
      const outcome = await callHook(hook, entry.id);
      if (!outcome.ok) failures.push(outcome.error);
    }
  }
  await runCleanups(cleanups, entry.id, failures);
  await drain(state.tracked, entry.id, state.options.hookTimeout, failures);
  state.tracked = null;
  report(entry, failures.length > 0 ? 'failed' : 'passed', failures, duration);
}

async function runAllHooks(suite, hooks, cleanups) {
  for (const hook of hooks) {
    state.tracked = [];
    const outcome = await callHook(hook, -1);
    const failures = outcome.ok ? [] : [outcome.error];
    const timeout = hook.timeout ?? state.options.hookTimeout;
    await drain(state.tracked, -1, timeout, failures);
    state.tracked = null;
    if (failures.length > 0) {
      reportSuiteError(suite, failures[0]);
      return false;
    }
    if (typeof outcome.value === 'function') cleanups.push(outcome.value);
  }
  return true;
}

async function runSuite(suite, outer) {
  if (suite.returnedPromise) {
    const message = `compact-test: describe('${suite.name}') returned a promise; describe callbacks must be synchronous`;
    reportSuiteError(suite, new ErrorCtor(message));
  }
  const cleanups = [];
  const afterAll = suite.afterAll.slice().reverse();
  if (suite.empty && !emptyRuns(suite)) {
    reportSuiteNotRun(suite, false);
    return;
  }
  if (suite.empty) {
    await runAllHooks(suite, suite.beforeAll, cleanups);
    await runAllHooks(suite, afterAll, cleanups);
    const error = new ErrorCtor(`No test found in suite ${suite.name}`);
    reportSuiteError(suite, error);
    return;
  }
  if (!hasRunnable(suite)) {
    reportSuiteNotRun(suite, false);
    return;
  }
  const chain = [...outer, suite];
  if (await runAllHooks(suite, suite.beforeAll, cleanups)) {
    for (const child of suite.children) {
      if (child.kind === 'test') {
        await runTest(child, chain);
      } else {
        await runSuite(child, chain);
      }
    }
  } else {
    reportSuiteNotRun(suite, true);
  }
  await runAllHooks(suite, afterAll, []);
  const failures = [];
  await runCleanups(cleanups, -1, failures);
  for (const failure of failures) reportSuiteError(suite, failure);
}

/** Resolves from a 0 ms timer: every 0 ms timer set before it has fired. */
function zeroTimer() {
  return new PromiseCtor((resolve) => {
    setTimer(resolve, 0);
  });
}

/**
 * Runs the collected tree; nothing when the spec failed to load. Work already due when
 * the last hook ends runs and is reported: one immediate turn, one 0 ms timer turn,
 * one more immediate turn. What runs later is not waited for. Assertions made outside
 * any test or hook are settled after that work.
 */
export async function run() {
  if (state.step !== 'planned') return;
  state.step = 'running';
  await runSuite(state.root, []);
  await nextTurn();
  await zeroTimer();
  await nextTurn();
  if (state.loose.length > 0) {
    const timeout = state.options.hookTimeout;
    const args = [state.loose];
    const outcome = await invoke(settleTracked, args, -1, timeout, false);
    if (!outcome.ok) {
      const error = outcome.timedOut ? looseTimeout(timeout) : outcome.error;
      internal.unhandled(error, 'rejection');
    }
  }
  state.step = 'done';
}

function looseTimeout(timeout) {
  const message = `compact-test: an unawaited assertion made outside any test or hook did not settle in ${timeout}ms`;
  return new ErrorCtor(message);
}
