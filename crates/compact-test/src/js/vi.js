// The `vi` subset: `fn`, `spyOn`, `hoisted`, `clearAllMocks`, `restoreAllMocks` and
// `mock(specifier, factory)`, plus the call matchers. Every other `vi` name throws,
// naming what is supported.
import { equals } from 'compact-test/internal/equals';
import { addMatchers } from 'compact-test/internal/expect';
import { display } from 'compact-test/internal/format';
import { beforeEveryTest } from 'compact-test/internal/runner';

const internal = globalThis[Symbol.for('compact-test.internal')];
const TypeErrorCtor = TypeError;
const ErrorCtor = Error;
const promiseResolve = Promise.resolve.bind(Promise);
const ProxyCtor = Proxy;
const StringCtor = String;
const defineProperty = Object.defineProperty;
const deleteProperty = Reflect.deleteProperty;
const getOwnPropertyDescriptor = Object.getOwnPropertyDescriptor;
const getPrototypeOf = Object.getPrototypeOf;
const hasOwn = Object.hasOwn;
const objectKeys = Object.keys;

const mockKey = Symbol('compact-test.mock');
/** Every mock function of this file, for `vi.clearAllMocks`. */
const created = [];
/** Every spy of this file not yet restored, for `vi.restoreAllMocks`. */
const spies = [];

/**
 * Web globals Node has and the engine lacks. `vi.spyOn(globalThis, name)` gives each a
 * spy with no original, as a spec under Node finds a function there. A runner test
 * pins every name as absent from the engine.
 */
const ABSENT_WEB_GLOBALS = ['fetch'];

/** Mock methods vitest has and compact-test does not. */
const UNSUPPORTED_METHODS = [
  'mockReturnValue',
  'mockReturnValueOnce',
  'mockImplementationOnce',
  'mockRejectedValue',
  'mockRejectedValueOnce',
  'mockClear',
  'mockReset',
  'mockRestore',
  'mockName',
  'mockReturnThis',
  'withImplementation',
];

function isObjectLike(value) {
  if (value === null) return false;
  return typeof value === 'object' || typeof value === 'function';
}

function isThenable(value) {
  return isObjectLike(value) && typeof value.then === 'function';
}

function isMock(value) {
  return typeof value === 'function' && hasOwn(value, mockKey);
}

/**
 * `vi.fn(impl?)`: records each call's arguments and result. A call uses the next
 * `*Once` value first, then the implementation, else returns `undefined`.
 */
function fn(impl) {
  if (impl !== undefined && typeof impl !== 'function') {
    throw new TypeErrorCtor('compact-test: vi.fn expects a function');
  }
  const spy = makeMock(impl, 'vi.fn()');
  created.push(spy[mockKey]);
  return spy;
}

/** A mock function; `label` is what the call matchers' messages call it. */
function makeMock(impl, label) {
  const state = { calls: [], results: [], once: [], impl, label };
  const spy = function (...args) {
    state.calls.push(args);
    const next = state.once.length > 0 ? state.once.shift() : state.impl;
    try {
      const value = next === undefined ? undefined : next.apply(this, args);
      state.results.push({ type: 'return', value });
      return value;
    } catch (error) {
      state.results.push({ type: 'throw', value: error });
      throw error;
    }
  };
  defineProperty(spy, mockKey, { value: state });
  spy.mock = { calls: state.calls, results: state.results };
  spy.mockImplementation = (next) => {
    state.impl = next;
    return spy;
  };
  spy.mockResolvedValue = (value) => {
    state.impl = () => promiseResolve(value);
    return spy;
  };
  spy.mockResolvedValueOnce = (value) => {
    state.once.push(() => promiseResolve(value));
    return spy;
  };
  for (const name of UNSUPPORTED_METHODS) {
    spy[name] = () => {
      throw new ErrorCtor(`compact-test: ${name} is not supported`);
    };
  }
  return spy;
}

/** The descriptor of `key` on `object` or on the nearest prototype holding it. */
function findDescriptor(object, key) {
  for (let at = object; at !== null; at = getPrototypeOf(at)) {
    const descriptor = getOwnPropertyDescriptor(at, key);
    if (descriptor !== undefined) return descriptor;
  }
  return undefined;
}

/**
 * `vi.spyOn(object, key)`: replaces the function at `key` with a mock that calls it
 * with the same `this`. The spy is an own property with the found property's flags; a
 * non-configurable, non-writable one throws. A property that already holds a mock
 * returns that mock.
 */
function spyOn(object, key, accessType) {
  if (accessType !== undefined) {
    const shown = StringCtor(accessType);
    const message = `compact-test: vi.spyOn with access type '${shown}' is not supported`;
    throw new TypeErrorCtor(message);
  }
  if (object === undefined || object === null) {
    const message =
      'The vi.spyOn() function could not find an object to spy upon. The first argument must be defined.';
    throw new ErrorCtor(message);
  }
  if (!isObjectLike(object)) {
    throw new ErrorCtor('Vitest cannot spy on a primitive value.');
  }
  const found = findDescriptor(object, key);
  const listed = object === globalThis && ABSENT_WEB_GLOBALS.includes(key);
  if (found === undefined && !listed) {
    const message = `The property "${StringCtor(key)}" is not defined on the object.`;
    throw new ErrorCtor(message);
  }
  const original = found === undefined ? undefined : object[key];
  if (isMock(original)) return original;
  const absent = listed && original === undefined;
  if (!absent && typeof original !== 'function') {
    const message = `vi.spyOn() can only spy on a function. Received ${typeof original}.`;
    throw new ErrorCtor(message);
  }
  const spy = makeMock(original, StringCtor(key));
  const entry = { object, key, own: getOwnPropertyDescriptor(object, key) };
  defineProperty(object, key, {
    value: spy,
    writable: found?.writable ?? true,
    enumerable: found?.enumerable ?? true,
    configurable: found?.configurable ?? true,
  });
  const state = spy[mockKey];
  spy.mockRestore = () => {
    restore(entry);
    state.calls.length = 0;
    state.results.length = 0;
    state.once.length = 0;
    state.impl = original;
  };
  created.push(state);
  spies.push(entry);
  return spy;
}

/** Puts back the property a spy replaced, or deletes it when it was not own. */
function restore(entry) {
  if (entry.restored) return;
  entry.restored = true;
  if (entry.own === undefined) {
    deleteProperty(entry.object, entry.key);
  } else {
    defineProperty(entry.object, entry.key, entry.own);
  }
}

/** Restores every spy of the file; calls and implementations stay. */
function restoreAllMocks() {
  for (const entry of spies) restore(entry);
  spies.length = 0;
}

/** `vi.hoisted(factory)`: the factory's value. Nothing is hoisted. */
function hoisted(factory) {
  if (typeof factory !== 'function') {
    throw new TypeErrorCtor('compact-test: vi.hoisted expects a function');
  }
  return factory();
}

/** Empties every mock's calls and results; implementations and queues stay. */
function clearAllMocks() {
  for (const state of created) {
    state.calls.length = 0;
    state.results.length = 0;
  }
}

// vitest's default `clearMocks`: each test starts with no recorded calls.
beforeEveryTest(clearAllMocks);

/** Node 24's `builtinModules` that also resolve without the `node:` prefix. */
const NODE_BUILTIN_LINES = [
  '_http_agent _http_client _http_common _http_incoming',
  '_http_outgoing _http_server _stream_duplex _stream_passthrough',
  '_stream_readable _stream_transform _stream_wrap _stream_writable',
  '_tls_common _tls_wrap assert assert/strict async_hooks buffer',
  'child_process cluster console constants crypto dgram',
  'diagnostics_channel dns dns/promises domain events fs fs/promises',
  'http http2 https inspector inspector/promises module net os path',
  'path/posix path/win32 perf_hooks process punycode querystring',
  'readline readline/promises repl stream stream/consumers',
  'stream/promises stream/web string_decoder sys timers',
  'timers/promises tls trace_events tty url util util/types v8 vm',
  'wasi worker_threads zlib',
];
const NODE_BUILTINS = NODE_BUILTIN_LINES.join(' ').split(' ');

/** Built-ins only the runner imports: a mock of one would reach the package's entry. */
const INTERNAL_PREFIXES = [
  'compact-test/internal/',
  'compact-simulate/internal/',
];

/** URL prefixes `vi.mock` refuses: files, Node builtins and the engine's modules. */
const URL_PREFIXES = ['file:', 'node:', 'engine:', 'engine-main:'];

/**
 * A package specifier: not relative, absolute, a URL, a Node builtin or an internal
 * module. `register` in Rust refuses the same, whoever calls; this check gives the
 * `TypeError`.
 */
function isBare(specifier) {
  if (typeof specifier !== 'string' || specifier === '') return false;
  for (const prefix of ['.', '/', ...URL_PREFIXES, ...INTERNAL_PREFIXES]) {
    if (specifier.startsWith(prefix)) return false;
  }
  return !NODE_BUILTINS.includes(specifier);
}

/**
 * `vi.mock(specifier, factory)`: every later import of exactly `specifier` gets the
 * factory's object. The factory runs now, once. A specifier some module already
 * imported is refused, since nothing is hoisted.
 */
function mock(specifier, factory) {
  if (!isBare(specifier)) {
    const shown = StringCtor(specifier);
    const message = `compact-test: vi.mock supports bare package specifiers only; got '${shown}'`;
    throw new TypeErrorCtor(message);
  }
  if (typeof factory !== 'function') {
    const message =
      'compact-test: vi.mock needs a factory; automocking is not supported';
    throw new TypeErrorCtor(message);
  }
  const value = factory();
  if (isThenable(value)) {
    value.then(undefined, () => {});
    const message = 'compact-test: an async vi.mock factory is not supported';
    throw new TypeErrorCtor(message);
  }
  if (!isObjectLike(value)) {
    const message = `compact-test: vi.mock factory for '${specifier}' must return an object`;
    throw new TypeErrorCtor(message);
  }
  internal.mock(specifier, value, objectKeys(value));
}

const supported = {
  fn,
  spyOn,
  hoisted,
  clearAllMocks,
  restoreAllMocks,
  mock,
};

export const vi = new ProxyCtor(supported, {
  get(target, key) {
    if (typeof key === 'symbol' || key === 'then') return undefined;
    if (hasOwn(target, key)) return target[key];
    const message = `compact-test: vi.${key} is not supported (supported: vi.fn, vi.spyOn, vi.hoisted, vi.mock, vi.clearAllMocks, vi.restoreAllMocks)`;
    throw new TypeErrorCtor(message);
  },
});

function spyState(actual) {
  if (!isMock(actual)) {
    const message = `${display(actual)} is not a spy or a call to a spy!`;
    throw new TypeErrorCtor(message);
  }
  return actual[mockKey];
}

addMatchers({
  toHaveBeenCalled(actual) {
    const { calls, label } = spyState(actual);
    const count = calls.length;
    return {
      pass: count > 0,
      message: (not) => {
        if (not) {
          return `expected "${label}" to not be called at all, but actually been called ${count} times`;
        }
        return `expected "${label}" to be called at least once`;
      },
    };
  },
  toHaveBeenCalledWith(actual, ...args) {
    const { calls, label } = spyState(actual);
    const matches = (call) =>
      call.length === args.length && equals(call, args, false);
    return {
      pass: calls.some(matches),
      message: (not) => {
        const to = not ? 'to not be' : 'to be';
        return `expected "${label}" ${to} called with arguments: ${display(args)}`;
      },
      diff: [args, calls.length > 0 ? calls[calls.length - 1] : []],
    };
  },
  toHaveBeenCalledTimes(actual, expected) {
    const { calls, label } = spyState(actual);
    const count = calls.length;
    if (typeof expected !== 'number') {
      const message = `compact-test: toHaveBeenCalledTimes expects a number, got ${display(expected)}`;
      throw new TypeErrorCtor(message);
    }
    return {
      pass: count === expected,
      message: (not) => {
        if (not) {
          return `expected "${label}" to not be called ${expected} times`;
        }
        return `expected "${label}" to be called ${expected} times, but got ${count} times`;
      },
    };
  },
});
