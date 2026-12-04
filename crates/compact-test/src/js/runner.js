// The test tree: built while the spec loads, then run in declaration order. Every
// result leaves through the internal ops as soon as it is known.
import { display } from 'compact-test/internal/format';

const internal = globalThis[Symbol.for('compact-test.internal')];
const ErrorCtor = Error;
const TypeErrorCtor = TypeError;
const ProxyCtor = Proxy;
const StringCtor = String;

const state = {
  step: 'idle',
  options: null,
  root: null,
  stack: [],
  tests: [],
  describes: 0,
};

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

function newSuite(name, parent) {
  return {
    kind: 'suite',
    name,
    parent,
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

/** `(fn)`, `(fn, timeout)`, `(fn, { timeout })` or `({ timeout }, fn)`. */
function parseArgs(api, first, second) {
  const optionsFirst = first !== null && typeof first === 'object';
  const fn = optionsFirst ? second : first;
  const options = optionsFirst ? first : second;
  if (fn !== undefined && typeof fn !== 'function') {
    throw new TypeErrorCtor(`compact-test: ${api} expects a function`);
  }
  if (typeof options === 'number') return { fn, timeout: options };
  if (options === undefined) return { fn, timeout: undefined };
  if (options !== null && typeof options === 'object') {
    return { fn, timeout: options.timeout };
  }
  const message = `compact-test: ${api} expects a timeout or an options object`;
  throw new TypeErrorCtor(message);
}

function addSuite(name, first, second) {
  collecting('describe');
  const title = nameOf('describe', name);
  const { fn } = parseArgs('describe', first, second);
  const parent = current();
  const suite = newSuite(title, parent);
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

function addTest(name, first, second) {
  collecting('it');
  const title = nameOf('it', name);
  const { fn } = parseArgs('it', first, second);
  const parent = current();
  const entry = {
    kind: 'test',
    id: state.tests.length,
    title,
    fn,
    suite: parent,
    status: fn === undefined ? 'todo' : 'run',
  };
  state.tests.push(entry);
  parent.children.push(entry);
}

function addHook(kind, fn) {
  collecting(kind);
  if (typeof fn !== 'function') {
    throw new TypeErrorCtor(`compact-test: ${kind} expects a function`);
  }
  current()[kind].push({ fn });
}

export function describe(name, first, second) {
  addSuite(name, first, second);
}

export function it(name, first, second) {
  addTest(name, first, second);
}

export const test = it;

export function beforeAll(fn) {
  addHook('beforeAll', fn);
}

export function afterAll(fn) {
  addHook('afterAll', fn);
}

export function beforeEach(fn) {
  addHook('beforeEach', fn);
}

export function afterEach(fn) {
  addHook('afterEach', fn);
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
  return payload;
}

function reportSuiteError(suite, error) {
  internal.suiteError({
    kind: 'suite',
    suite: pathOf(suite),
    error: toPayload(error),
  });
}

/** Starts collecting a spec file into a fresh tree. */
export function begin(options) {
  state.options = options;
  state.root = newSuite('', null);
  state.stack = [];
  state.tests = [];
  state.describes = 0;
  state.step = 'collect';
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
  if (suite.parent !== null && count === 0) suite.empty = true;
  return count;
}

/** Ends collection and sends the plan: every test, in declaration order. */
export function finish() {
  state.step = 'planned';
  countTests(state.root);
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

async function invoke(fn, args, testId, timeout, hook) {
  internal.enter(testId, timeout, hook);
  const outcome = { ok: true, value: undefined, error: undefined, elapsed: 0 };
  try {
    const value = fn(...args);
    outcome.value = isThenable(value) ? await value : value;
  } catch (error) {
    outcome.ok = false;
    outcome.error = error;
  }
  outcome.elapsed = internal.leave();
  return outcome;
}

function callHook(fn, testId) {
  return invoke(fn, [], testId, state.options.hookTimeout, true);
}

function hasRunnable(suite) {
  for (const child of suite.children) {
    if (child.kind === 'test' ? child.status === 'run' : hasRunnable(child)) {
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

/** Reports every test under `suite` as skipped, or todo for a todo test. */
function reportNotRun(suite) {
  for (const child of suite.children) {
    if (child.kind === 'suite') {
      reportNotRun(child);
    } else {
      report(child, child.status === 'todo' ? 'todo' : 'skipped', [], 0);
    }
  }
}

async function runCleanups(cleanups, testId, failures) {
  for (const cleanup of cleanups.slice().reverse()) {
    const outcome = await callHook(cleanup, testId);
    if (!outcome.ok) failures.push(outcome.error);
  }
}

async function runBeforeEach(entry, chain, failures, cleanups) {
  for (const suite of chain) {
    for (const hook of suite.beforeEach) {
      const outcome = await callHook(hook.fn, entry.id);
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

async function runTest(entry, chain) {
  if (entry.status !== 'run') {
    report(entry, entry.status === 'todo' ? 'todo' : 'skipped', [], 0);
    return;
  }
  const failures = [];
  const cleanups = [];
  let duration = 0;
  await runBeforeEach(entry, chain, failures, cleanups);
  if (failures.length === 0) {
    const timeout = state.options.testTimeout;
    const outcome = await invoke(entry.fn, [context], entry.id, timeout, false);
    duration = outcome.elapsed;
    if (!outcome.ok) failures.push(outcome.error);
  }
  for (const suite of chain.slice().reverse()) {
    for (const hook of suite.afterEach.slice().reverse()) {
      const outcome = await callHook(hook.fn, entry.id);
      if (!outcome.ok) failures.push(outcome.error);
    }
  }
  await runCleanups(cleanups, entry.id, failures);
  report(entry, failures.length > 0 ? 'failed' : 'passed', failures, duration);
}

async function runAllHooks(suite, hooks, cleanups) {
  for (const hook of hooks) {
    const outcome = await callHook(hook.fn, -1);
    if (!outcome.ok) {
      reportSuiteError(suite, outcome.error);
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
  if (suite.empty) {
    await runAllHooks(suite, suite.beforeAll, cleanups);
    await runAllHooks(suite, afterAll, cleanups);
    const error = new ErrorCtor(`No test found in suite ${suite.name}`);
    reportSuiteError(suite, error);
    return;
  }
  if (!hasRunnable(suite)) {
    reportNotRun(suite);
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
    reportNotRun(suite);
  }
  await runAllHooks(suite, afterAll, []);
  const failures = [];
  await runCleanups(cleanups, -1, failures);
  for (const failure of failures) reportSuiteError(suite, failure);
}

/** Runs the collected tree; nothing when the spec failed to load. */
export async function run() {
  if (state.step !== 'planned') return;
  state.step = 'running';
  await runSuite(state.root, []);
  state.step = 'done';
}
