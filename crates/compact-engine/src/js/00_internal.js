// Builds the engine's internal registry. The registry holds shim objects and helpers,
// never deno_core itself: user code can read it, and only the closures here see `core`.
// Every bootstrap file is strict, so a sloppy user callback reads `caller` as null.
// biome-ignore lint/suspicious/noRedundantUseStrict: the engine runs this file as a classic script
'use strict';

((core) => {
  const ops = core.ops;
  const config = ops.op_engine_config();

  // deno_core copies only the keys listed under this symbol onto the error Rust sees.
  const additionalKeys = Symbol.for('errorAdditionalPropertyKeys');

  const internal = {
    config,
    /** Writes text to the configured console stream. */
    print(text, isErr) {
      ops.op_engine_print(text, isErr);
    },
    /** An error whose `code` reaches both JS and the engine's `ScriptError`. */
    codedError(ErrorClass, code, message) {
      const error = new ErrorClass(message);
      error.code = code;
      Object.defineProperty(error, additionalKeys, {
        value: ['code'],
        enumerable: false,
      });
      return error;
    },
    /** The `Received ...` tail of Node's argument errors. */
    describe(value) {
      if (value === null || value === undefined) {
        return `Received ${value}`;
      }
      if (typeof value === 'function') {
        return `Received function ${value.name}`;
      }
      if (typeof value === 'object') {
        const name = value.constructor?.name;
        return name
          ? `Received an instance of ${name}`
          : 'Received [Object: null prototype]';
      }
      let shown = String(value);
      if (typeof value === 'string') {
        shown = `'${value.length > 25 ? `${value.slice(0, 25)}...` : value}'`;
      } else if (typeof value === 'bigint') {
        shown = `${value}n`;
      }
      return `Received type ${typeof value} (${shown})`;
    },
    /**
     * A stand-in for a capability the engine does not provide: reads and `typeof` work,
     * and so do nested reads, but a call or `new` throws `ERR_ENGINE_UNAVAILABLE`.
     */
    inert(path) {
      const unavailable = () =>
        internal.codedError(
          Error,
          'ERR_ENGINE_UNAVAILABLE',
          `compact-engine: ${path} is not available`,
        );
      const children = new Map();
      const thrower = function inert() {
        throw unavailable();
      };
      return new Proxy(thrower, {
        get(_, key) {
          internal.record('inert', path);
          if (key === 'prototype') {
            return thrower.prototype;
          }
          if (typeof key === 'symbol' || key === 'then') {
            return undefined;
          }
          if (!children.has(key)) {
            children.set(key, internal.inert(`${path}.${key}`));
          }
          return children.get(key);
        },
        apply() {
          internal.record('inert', path);
          throw unavailable();
        },
        construct() {
          internal.record('inert', path);
          throw unavailable();
        },
      });
    },
    /** Counts one use of a capability; a no-op unless tracing is on. */
    record() {},
  };

  Object.defineProperty(globalThis, Symbol.for('compact-engine.internal'), {
    value: internal,
    enumerable: false,
  });
})(globalThis.Deno.core);
