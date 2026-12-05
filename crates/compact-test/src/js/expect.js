// `expect` and its matchers. Messages copy vitest's text. A recorded vitest pass stays a
// pass; an argument of a kind vitest never recorded throws.
import {
  any,
  equals,
  hasIterator,
  isAsymmetric,
  matchesObject,
} from 'compact-test/internal/equals';
import {
  className,
  diffKey,
  display,
  pretty,
} from 'compact-test/internal/format';
import { track } from 'compact-test/internal/runner';

const internal = globalThis[Symbol.for('compact-test.internal')];
const ErrorCtor = Error;
const TypeErrorCtor = TypeError;
const ProxyCtor = Proxy;
const promiseResolve = Promise.resolve.bind(Promise);
const promiseReject = Promise.reject.bind(Promise);
const RegExpCtor = RegExp;
const MapCtor = Map;
const SetCtor = Set;
const StringCtor = String;
const ObjectCtor = Object;
const BooleanCtor = Boolean;
const ObjectIs = Object.is;
const objectKeys = Object.keys;
const hasOwn = Object.hasOwn;
const isArray = Array.isArray;
const isView = ArrayBuffer.isView;
const reflectGet = Reflect.get;
const THEN = 'then';

function failure(name, message) {
  const error = new ErrorCtor(message);
  error.name = name;
  return error;
}

function isObjectLike(value) {
  if (value === null) return false;
  return typeof value === 'object' || typeof value === 'function';
}

function isThenable(value) {
  return isObjectLike(value) && typeof value.then === 'function';
}

function typeName(value) {
  if (value === null) return 'null';
  if (typeof value !== 'object') return typeof value;
  return className(value) || 'Object';
}

/**
 * Whether a truthy thrown value passes `toThrow(string)` or `toThrow(regexp)`, as chai
 * judges it: a value with no `message` never does.
 */
function messageMatches(thrown, test) {
  const text = typeof thrown === 'string' ? thrown : thrown.message;
  if (text === undefined) return false;
  return test(text);
}

/** The message a `toThrow(string)` or `toThrow(regexp)` mismatch shows. */
function shownMessage(thrown) {
  if (typeof thrown === 'string') return thrown;
  return (isObjectLike(thrown) && thrown.message) || '';
}

/** What a thrown value's message is, for `toThrow`: empty for a value with none. */
function messageOf(thrown) {
  if (typeof thrown === 'string') return thrown;
  if (isObjectLike(thrown) && 'message' in thrown) {
    return StringCtor(thrown.message);
  }
  return '';
}

function thrownText(thrown) {
  if (thrown instanceof ErrorCtor) return display(thrown);
  if (isObjectLike(thrown)) return messageOf(thrown);
  return StringCtor(thrown);
}

function checkNumeric(side, value) {
  if (typeof value === 'number' || typeof value === 'bigint') return;
  const message = `${side} value must be number or bigint, received "${typeof value}"`;
  throw new TypeErrorCtor(message);
}

/** A number or bigint as ordering messages show it. */
function showNumeric(value) {
  return typeof value === 'bigint' ? `${value}n` : StringCtor(value);
}

function ordering(verb, compare) {
  return (actual, expected) => {
    checkNumeric('actual', actual);
    checkNumeric('expected', expected);
    return {
      pass: compare(actual, expected),
      message: (not) => {
        const to = not ? 'to be not' : 'to be';
        const shown = showNumeric(expected);
        return `expected ${showNumeric(actual)} ${to} ${verb} ${shown}`;
      },
    };
  };
}

const greater = (a, e) => a > e;
const greaterOrEqual = (a, e) => a >= e;
const less = (a, e) => a < e;
const lessOrEqual = (a, e) => a <= e;

function deepEqual(strict) {
  const verb = strict ? 'strictly equal' : 'deeply equal';
  return (actual, expected) => ({
    pass: equals(actual, expected, strict),
    message: (not) => {
      const to = not ? 'to not' : 'to';
      return `expected ${display(actual)} ${to} ${verb} ${display(expected)}`;
    },
    diff: [expected, actual],
  });
}

/** How `toThrow(expected)` judges a thrown value, for each kind of `expected`. */
function throwCheck(expected, shown) {
  if (typeof expected === 'string') {
    // chai's own call: a message with no `indexOf` throws its `TypeError`,
    // under `.not` too.
    const includes = (comparisonString) =>
      comparisonString.indexOf(expected) !== -1;
    return {
      test: (thrown) => messageMatches(thrown, includes),
      mismatch: (thrown) => {
        const got = display(shownMessage(thrown));
        return `expected ${shown} to throw error including '${expected}' but got ${got}`;
      },
      negated: `expected ${shown} to throw error not including '${expected}'`,
    };
  }
  if (expected instanceof RegExpCtor) {
    const matches = (text) => {
      expected.lastIndex = 0;
      return expected.test(text);
    };
    return {
      test: (thrown) => messageMatches(thrown, matches),
      mismatch: (thrown) => {
        const got = display(shownMessage(thrown));
        return `expected ${shown} to throw error matching ${expected} but got ${got}`;
      },
      negated: `expected ${shown} to throw error not matching ${expected}`,
    };
  }
  if (isAsymmetric(expected)) {
    return {
      test: (thrown) => expected.asymmetricMatch(thrown),
      mismatch: () => `expected ${shown} to throw error matching ${expected}`,
      negated: `expected ${shown} to throw error not matching ${expected}`,
    };
  }
  if (expected instanceof ErrorCtor) {
    const text = display(expected);
    return {
      test: (thrown) => equals(thrown, expected, false),
      mismatch: () => `expected a thrown error to be ${text}`,
      negated: `expected a thrown error not to be ${text}`,
    };
  }
  if (typeof expected === 'function') {
    const name = expected.name;
    return {
      test: (thrown) => thrown instanceof expected,
      mismatch: () => `expected error to be instance of ${name}`,
      negated: `expected error not to be instance of ${name}`,
    };
  }
  const message = `compact-test: toThrow expects a string, a RegExp, an Error class, an Error or an asymmetric matcher, got ${display(expected)}`;
  throw new TypeErrorCtor(message);
}

/**
 * Calls `actual` and judges what it threw. Under `.rejects` the rejection reason is the
 * thrown value. A non-function actual fails under `.not` too.
 */
function toThrow(actual, expected) {
  const rejected = this.rejected;
  const shown = rejected ? '[Function]' : display(actual);
  let threw = rejected;
  let thrown = rejected ? actual : undefined;
  if (!rejected) {
    if (typeof actual !== 'function') {
      throw failure('AssertionError', `expected ${shown} to be a function`);
    }
    try {
      actual();
    } catch (error) {
      threw = true;
      thrown = error;
    }
  }
  const noThrow = `expected ${shown} to throw an error`;
  if (expected === undefined) {
    return {
      pass: threw,
      message: (not) => {
        if (!not) return noThrow;
        const text = thrownText(thrown);
        return `expected ${shown} to not throw an error but '${text}' was thrown`;
      },
    };
  }
  const judge = throwCheck(expected, shown);
  // chai skips the message check on a falsy thrown value, under `.not` too.
  const byMessage =
    typeof expected === 'string' || expected instanceof RegExpCtor;
  if (threw && !thrown && byMessage) {
    return { pass: !this.negate, message: () => '' };
  }
  return {
    pass: threw && judge.test(thrown),
    message: (not) => {
      if (not) return judge.negated;
      return threw ? judge.mismatch(thrown) : noThrow;
    },
  };
}

/** `a.b[1]` or `['a', 'b']` as a list of keys. */
function pathKeys(path) {
  if (isArray(path)) return path.map(StringCtor);
  return path.replace(/\[(\w+)\]/g, '.$1').split('.');
}

/** The value at `path`, or `found: false`. A literal key equal to the path wins. */
function readPath(actual, path) {
  if (typeof path === 'string' && path in ObjectCtor(actual)) {
    return { found: true, value: actual[path] };
  }
  let value = actual;
  for (const key of pathKeys(path)) {
    if (value === null || value === undefined) return { found: false };
    if (!(key in ObjectCtor(value))) return { found: false };
    value = value[key];
  }
  return { found: true, value };
}

function toHaveProperty(actual, path, ...rest) {
  if (actual === null || actual === undefined) {
    const message = `.toHaveProperty() expects to receive a valid object, but got ${actual}`;
    throw new TypeErrorCtor(message);
  }
  if (typeof path !== 'string' && !isArray(path)) {
    const message = `compact-test: toHaveProperty expects a string or an array path, got ${display(path)}`;
    throw new TypeErrorCtor(message);
  }
  const { found, value } = readPath(actual, path);
  const withValue = rest.length > 0;
  const shownPath = isArray(path) ? path.join('.') : path;
  const tail = withValue ? ` with value ${display(rest[0])}` : '';
  return {
    pass: found && (!withValue || equals(value, rest[0], false)),
    message: (not) => {
      const to = not ? 'to not' : 'to';
      return `expected ${display(actual)} ${to} have property "${shownPath}"${tail}`;
    },
  };
}

function toHaveLength(actual, expected) {
  if (typeof expected !== 'number') {
    const message = `compact-test: toHaveLength expects a number, got ${display(expected)}`;
    throw new TypeErrorCtor(message);
  }
  if (actual === null || actual === undefined) {
    const message = `compact-test: toHaveLength needs a value with a length, got ${actual}`;
    throw new TypeErrorCtor(message);
  }
  const shown = display(actual);
  let length;
  if (actual instanceof MapCtor || actual instanceof SetCtor) {
    length = actual.size;
  } else if ('length' in ObjectCtor(actual)) {
    length = actual.length;
  } else {
    const message = `expected ${shown} to have property 'length'`;
    throw failure('AssertionError', message);
  }
  return {
    pass: length === expected,
    message: (not) => {
      if (not) return `expected ${shown} to not have a length of ${expected}`;
      return `expected ${shown} to have a length of ${expected} but got ${length}`;
    },
  };
}

/** `===` membership; a `Set` is iterated, never asked through its `has`. */
function contains(actual, expected, shown) {
  if (isArray(actual) || isView(actual)) {
    return actual.indexOf(expected) !== -1;
  }
  if (hasIterator(actual)) {
    for (const member of actual) {
      if (member === expected) return true;
    }
    return false;
  }
  const message = `compact-test: toContain needs a string or an iterable, got ${shown}`;
  throw new TypeErrorCtor(message);
}

function toContain(actual, expected) {
  const shown = display(actual);
  const item = display(expected);
  if (typeof actual === 'string') {
    return {
      pass: actual.includes(StringCtor(expected)),
      message: (not) => {
        const to = not ? 'not to contain' : 'to contain';
        return `expected ${shown} ${to} ${item}`;
      },
    };
  }
  return {
    pass: contains(actual, expected, shown),
    message: (not) => {
      const to = not ? 'to not include' : 'to include';
      return `expected ${shown} ${to} ${item}`;
    },
  };
}

function toMatch(actual, expected) {
  if (typeof actual !== 'string') {
    const message = `.toMatch() expects to receive a string, but got ${typeof actual}`;
    throw new TypeErrorCtor(message);
  }
  let pass;
  if (expected instanceof RegExpCtor) {
    expected.lastIndex = 0;
    pass = expected.test(actual);
  } else if (typeof expected === 'string') {
    pass = actual.includes(expected);
  } else {
    const message = `compact-test: toMatch expects a string or a RegExp, got ${display(expected)}`;
    throw new TypeErrorCtor(message);
  }
  const shown = typeof expected === 'string' ? display(expected) : expected;
  return {
    pass,
    message: (not) => {
      const to = not ? 'not to match' : 'to match';
      return `expected ${display(actual)} ${to} ${shown}`;
    },
  };
}

function toBeInstanceOf(actual, expected) {
  if (typeof expected !== 'function') {
    const message = `The instanceof assertion needs a constructor but ${typeName(expected)} was given.`;
    throw failure('AssertionError', message);
  }
  return {
    pass: actual instanceof expected,
    message: (not) => {
      const to = not ? 'to not be' : 'to be';
      return `expected ${display(actual)} ${to} an instance of ${expected.name}`;
    },
  };
}

function toMatchObject(actual, expected) {
  if (!isObjectLike(expected)) {
    const message = `compact-test: toMatchObject expects an object, got ${display(expected)}`;
    throw new TypeErrorCtor(message);
  }
  return {
    pass: matchesObject(actual, expected),
    message: (not) => {
      const to = not ? 'to not' : 'to';
      return `expected ${display(actual)} ${to} match object ${display(expected)}`;
    },
    diff: [expected, actual],
  };
}

function toBeTypeOf(actual, expected) {
  if (typeof expected !== 'string') {
    const message = `compact-test: toBeTypeOf expects a type name, got ${display(expected)}`;
    throw new TypeErrorCtor(message);
  }
  return {
    pass: typeof actual === expected,
    message: (not) => {
      const to = not ? 'not to be' : 'to be';
      return `expected ${display(actual)} ${to} type of '${expected}'`;
    },
  };
}

function toBe(actual, expected) {
  const objects = isObjectLike(actual) && isObjectLike(expected);
  return {
    pass: ObjectIs(actual, expected),
    message: (not) => {
      const to = not ? 'not to be' : 'to be';
      return `expected ${display(actual)} ${to} ${display(expected)} // Object.is equality`;
    },
    diff: objects ? [expected, actual] : undefined,
  };
}

function strictCheck(verb, test, negated = `not ${verb}`) {
  return (actual) => ({
    pass: test(actual),
    message: (not) => `expected ${display(actual)} ${not ? negated : verb}`,
  });
}

const isDefined = (actual) => actual !== undefined;
const isUndefined = (actual) => actual === undefined;
const isNull = (actual) => actual === null;

/**
 * Each matcher returns `{ pass, message, diff? }`; `message(not)` gives the failure text
 * for the plain or the negated form. A matcher throws for an argument it cannot judge,
 * and `.not` never turns that into a pass. Matchers run with the assertion's state as
 * `this`.
 */
const matchers = {
  toBe,
  toEqual: deepEqual(false),
  toStrictEqual: deepEqual(true),
  toThrow,
  toThrowError: toThrow,
  toBeInstanceOf,
  toHaveLength,
  toMatch,
  toContain,
  toMatchObject,
  toHaveProperty,
  toBeTypeOf,
  toBeDefined: strictCheck('to be defined', isDefined, 'to be undefined'),
  toBeUndefined: strictCheck('to be undefined', isUndefined),
  toBeNull: strictCheck('to be null', isNull),
  toBeGreaterThan: ordering('greater than', greater),
  toBeGreaterThanOrEqual: ordering('greater than or equal to', greaterOrEqual),
  toBeLessThan: ordering('less than', less),
  toBeLessThanOrEqual: ordering('less than or equal to', lessOrEqual),
};

/** Adds matchers from another module, such as the call matchers. */
export function addMatchers(more) {
  for (const name of objectKeys(more)) matchers[name] = more[name];
}

/** Runs one matcher and throws its failure as an `errorName`. */
function check(state, name, args, errorName) {
  const result = matchers[name].apply(state, [state.actual, ...args]);
  if (BooleanCtor(result.pass) !== state.negate) return;
  const text = result.message(state.negate);
  const prefix = state.message === undefined ? '' : `${state.message}: `;
  const error = failure(errorName, `${prefix}${text}`);
  if (result.diff !== undefined && !state.negate) {
    const [expected, received] = result.diff;
    error[diffKey] = internal.diff(pretty(expected), pretty(received));
  }
  throw error;
}

/** The assertion as vitest's "not awaited" message spells it. */
function assertionText(state, name, args) {
  const not = state.negate ? '.not' : '';
  const expected = args.length > 0 ? 'expected' : '';
  return `expect(actual).${state.mode}${not}.${name}(${expected})`;
}

/** The promise a `.rejects` or `.resolves` assertion settles with. */
function settle(state, name, args) {
  const { actual, mode } = state;
  let source = actual;
  // vitest calls a function under `.rejects` only.
  if (mode === 'rejects' && typeof actual === 'function') {
    try {
      source = actual();
    } catch (error) {
      return promiseReject(error);
    }
  }
  if (!isThenable(source)) {
    const message = `You must provide a Promise to expect() when using .${mode}, not '${typeof source}'.`;
    throw new TypeErrorCtor(message);
  }
  const settled = (value, rejected) => ({ ...state, actual: value, rejected });
  return promiseResolve(source).then(
    (value) => {
      if (mode === 'rejects') {
        const message = `promise resolved "${display(value)}" instead of rejecting`;
        throw failure('Error', message);
      }
      check(settled(value, false), name, args, 'Error');
    },
    (reason) => {
      if (mode === 'resolves') {
        const message = `promise rejected "${display(reason)}" instead of resolving`;
        throw failure('Error', message);
      }
      check(settled(reason, true), name, args, 'Error');
    },
  );
}

/**
 * `.rejects` and `.resolves`: the matcher runs on the settled value, and the result is a
 * thenable the runner tracks, so an assertion nobody awaits still fails its test.
 */
function checkSettled(state, name, args) {
  const work = settle(state, name, args);
  const record = {
    awaited: false,
    text: assertionText(state, name, args),
    settled: work.then(
      () => ({ ok: true }),
      (error) => ({ ok: false, error }),
    ),
  };
  track(record);
  const then = (onFulfilled, onRejected) => {
    record.awaited = true;
    return work.then(onFulfilled, onRejected);
  };
  return {
    [THEN]: then,
    catch: (onRejected) => then(undefined, onRejected),
    finally: (onFinally) => {
      record.awaited = true;
      return work.finally(onFinally);
    },
  };
}

function assertion(state) {
  return new ProxyCtor(
    {},
    {
      get(_target, key) {
        if (key === 'not') {
          // vitest reads a second `.not` as the first; inverting twice would
          // pass a failing assertion.
          if (state.negate) {
            throw new TypeErrorCtor('compact-test: .not.not is not supported');
          }
          return assertion({ ...state, negate: true });
        }
        if (key === 'rejects' || key === 'resolves') {
          return assertion({ ...state, mode: key });
        }
        if (typeof key === 'string' && hasOwn(matchers, key)) {
          return (...args) => {
            if (state.mode !== null) return checkSettled(state, key, args);
            return check(state, key, args, 'AssertionError');
          };
        }
        if (typeof key === 'symbol') return undefined;
        if (key === 'then' || key === 'constructor' || key === 'toJSON') {
          return undefined;
        }
        const message = `compact-test: expect(...).${key} is not supported`;
        throw new TypeErrorCtor(message);
      },
    },
  );
}

function expectAny(Ctor) {
  if (typeof Ctor !== 'function') {
    const message = `compact-test: expect.any expects a constructor, got ${display(Ctor)}`;
    throw new TypeErrorCtor(message);
  }
  return any(Ctor);
}

function expectValue(actual, message) {
  return assertion({
    actual,
    message,
    negate: false,
    mode: null,
    rejected: false,
  });
}

/** Properties every function has; reading them is not an unsupported `expect.*`. */
const FUNCTION_KEYS = ['name', 'length', 'prototype', 'call', 'apply', 'bind'];

/** `expect(actual, message?)`: the message prefixes every failure. */
export const expect = new ProxyCtor(expectValue, {
  get(target, key) {
    if (key === 'any') return expectAny;
    if (typeof key === 'symbol' || key === 'then') return undefined;
    if (FUNCTION_KEYS.includes(key)) return reflectGet(target, key);
    const message = `compact-test: expect.${key} is not supported`;
    throw new TypeErrorCtor(message);
  },
});
