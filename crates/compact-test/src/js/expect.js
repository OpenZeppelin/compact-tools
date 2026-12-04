// `expect` and its matchers. Messages copy vitest's text.
import { display } from 'compact-test/internal/format';

const ErrorCtor = Error;
const TypeErrorCtor = TypeError;
const ProxyCtor = Proxy;
const ObjectIs = Object.is;
const hasOwn = Object.hasOwn;

function assertionError(message) {
  const error = new ErrorCtor(message);
  error.name = 'AssertionError';
  return error;
}

/**
 * Each matcher returns `{ pass, message }`; `message(not)` gives the failure text for the
 * plain or the negated form. A matcher throws for an argument it cannot judge.
 */
const matchers = {
  toBe(actual, expected) {
    return {
      pass: ObjectIs(actual, expected),
      message: (not) => {
        const verb = not ? 'not to be' : 'to be';
        return `expected ${display(actual)} ${verb} ${display(expected)} // Object.is equality`;
      },
    };
  },
};

function check(state, name, args) {
  const result = matchers[name](state.actual, ...args);
  if (result.pass === state.negate) {
    const text = result.message(state.negate);
    const prefix = state.message === undefined ? '' : `${state.message}: `;
    throw assertionError(`${prefix}${text}`);
  }
}

function assertion(state) {
  return new ProxyCtor(
    {},
    {
      get(_target, key) {
        if (key === 'not') {
          return assertion({ ...state, negate: !state.negate });
        }
        if (typeof key === 'string' && hasOwn(matchers, key)) {
          return (...args) => check(state, key, args);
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

/** `expect(actual, message?)`: the message prefixes every failure. */
export function expect(actual, message) {
  return assertion({ actual, message, negate: false });
}
