// AsyncLocalStorage over deno_core's async context, structuredClone and performance.
// biome-ignore lint/suspicious/noRedundantUseStrict: the engine runs this file as a classic script
'use strict';

((core, internal) => {
  const ops = core.ops;

  /** `callback` run with the async context `snapshot`, the current one restored after. */
  const runIn = (snapshot, callback, args) => {
    const previous = core.getAsyncContext();
    core.setAsyncContext(snapshot);
    try {
      return callback(...args);
    } finally {
      core.setAsyncContext(previous);
    }
  };

  class AsyncLocalStorage {
    #variable = new core.AsyncVariable();

    static bind(callback) {
      const snapshot = core.getAsyncContext();
      return (...args) => runIn(snapshot, callback, args);
    }

    static snapshot() {
      const snapshot = core.getAsyncContext();
      return (callback, ...args) => runIn(snapshot, callback, args);
    }

    getStore() {
      return this.#variable.get();
    }

    run(store, callback, ...args) {
      const previous = this.#variable.enter(store);
      try {
        return callback(...args);
      } finally {
        core.setAsyncContext(previous);
      }
    }

    exit(callback, ...args) {
      return this.run(undefined, callback, ...args);
    }

    enterWith(store) {
      this.#variable.enter(store);
    }

    disable() {
      this.#variable.enter(undefined);
    }
  }

  const NANOS_PER_MILLI = 1e6;
  const now = () => Number(ops.op_engine_hrtime()) / NANOS_PER_MILLI;
  const timeOrigin = Date.now() - now();

  globalThis.structuredClone = (value) => core.structuredClone(value);
  globalThis.performance = { now, timeOrigin };

  internal.AsyncLocalStorage = AsyncLocalStorage;
})(globalThis.Deno.core, globalThis[Symbol.for('compact-engine.internal')]);
