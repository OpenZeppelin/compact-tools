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

  // Stores are held as `{ value }`, so a store set to undefined differs from no store,
  // which reads as `defaultValue`.
  class AsyncLocalStorage {
    #variable = new core.AsyncVariable();
    #defaultValue;
    #name;

    constructor(options = {}) {
      if (options === null || typeof options !== 'object') {
        throw internal.codedError(
          TypeError,
          'ERR_INVALID_ARG_TYPE',
          `The "options" argument must be of type object. ${internal.describe(options)}`,
        );
      }
      this.#defaultValue = options.defaultValue;
      this.#name = String(options.name ?? '');
    }

    get name() {
      return this.#name;
    }

    static bind(callback) {
      const snapshot = core.getAsyncContext();
      return (...args) => runIn(snapshot, callback, args);
    }

    static snapshot() {
      const snapshot = core.getAsyncContext();
      return (callback, ...args) => runIn(snapshot, callback, args);
    }

    getStore() {
      const entry = this.#variable.get();
      return entry === undefined ? this.#defaultValue : entry.value;
    }

    run(store, callback, ...args) {
      const previous = this.#variable.enter({ value: store });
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
      this.#variable.enter({ value: store });
    }

    disable() {
      this.#variable.enter(undefined);
    }
  }

  const NANOS_PER_MILLI = 1e6;
  const now = () => Number(ops.op_engine_hrtime()) / NANOS_PER_MILLI;
  const timeOrigin = Date.now() - now();

  const cloneError = (message) =>
    new internal.DOMException(message, 'DataCloneError');

  /** The `transfer` buffers, checked as Node checks them before cloning. */
  const transferList = (options) => {
    if (options === undefined || options === null) {
      return [];
    }
    if (typeof options !== 'object' && typeof options !== 'function') {
      throw internal.codedError(
        TypeError,
        'ERR_INVALID_ARG_TYPE',
        "Failed to execute 'structuredClone': Options cannot be converted to a dictionary",
      );
    }
    const { transfer } = options;
    if (transfer === undefined) {
      return [];
    }
    if (
      transfer === null ||
      typeof transfer !== 'object' ||
      typeof transfer[Symbol.iterator] !== 'function'
    ) {
      throw internal.codedError(
        TypeError,
        'ERR_INVALID_ARG_TYPE',
        "Failed to execute 'structuredClone': transfer in Options can not be converted to sequence.",
      );
    }
    const buffers = [...transfer];
    for (const buffer of buffers) {
      if (
        buffer === null ||
        (typeof buffer !== 'object' && typeof buffer !== 'function')
      ) {
        throw internal.codedError(
          TypeError,
          'ERR_INVALID_ARG_TYPE',
          'Value is not an object',
        );
      }
    }
    for (const [index, buffer] of buffers.entries()) {
      if (!(buffer instanceof ArrayBuffer)) {
        throw cloneError('Found invalid value in transferList.');
      }
      if (buffers.indexOf(buffer) !== index) {
        throw cloneError('Transfer list contains duplicate ArrayBuffer');
      }
      // A WebAssembly.Memory buffer cannot be detached: every buffer is checked
      // before any is detached.
      if (buffer.detached || !ops.op_engine_detachable(buffer)) {
        throw cloneError('Cannot transfer object of unsupported type.');
      }
    }
    return buffers;
  };

  /**
   * Clones through V8's serializer. Transferred buffers are copied into the clone, then
   * detached, so the result is the same as a transfer.
   */
  const structuredClone = (...args) => {
    const [value, options] = args;
    if (args.length === 0) {
      throw internal.codedError(
        TypeError,
        'ERR_MISSING_ARGS',
        'The "The value argument must be specified" argument must be specified',
      );
    }
    const buffers = transferList(options);
    let clone;
    try {
      clone = core.structuredClone(value);
    } catch (error) {
      if (
        error instanceof TypeError &&
        error.message.endsWith('could not be cloned.')
      ) {
        throw cloneError(error.message);
      }
      throw error;
    }
    for (const buffer of buffers) {
      buffer.transfer();
    }
    return clone;
  };

  globalThis.structuredClone = structuredClone;
  globalThis.performance = { now, timeOrigin };

  internal.AsyncLocalStorage = AsyncLocalStorage;
})(globalThis.Deno.core, globalThis[Symbol.for('compact-engine.internal')]);
