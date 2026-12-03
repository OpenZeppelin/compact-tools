// Timers and immediates on deno_core's own queues. Each callback runs in the async
// context it was scheduled from, so AsyncLocalStorage stores survive them.
// biome-ignore lint/suspicious/noRedundantUseStrict: the engine runs this file as a classic script
'use strict';

((core, internal) => {
  const { codedError, describe } = internal;

  const checkCallback = (callback) => {
    if (typeof callback !== 'function') {
      throw codedError(
        TypeError,
        'ERR_INVALID_ARG_TYPE',
        `The "callback" argument must be of type function. ${describe(callback)}`,
      );
    }
  };

  /** `callback` bound to the async context current now. */
  const inContext = (callback) => {
    const snapshot = core.getAsyncContext();
    return (...args) => {
      const previous = core.getAsyncContext();
      core.setAsyncContext(snapshot);
      try {
        return callback(...args);
      } finally {
        core.setAsyncContext(previous);
      }
    };
  };

  const queueImmediate = (onImmediate, args) => {
    const immediate = {
      _onImmediate: onImmediate,
      _argv: args,
      _idleNext: null,
      _idlePrev: null,
      _destroyed: false,
    };
    immediate[core.kRefed] = true;
    core.immediateRefCount(true);
    core.queueImmediate(immediate);
    return immediate;
  };

  /**
   * `callback` whose exception is rethrown from an immediate. Thrown inside deno_core's
   * timer processing, it would end that processing before its bookkeeping, and no timer
   * would fire again.
   */
  const reportingLater =
    (callback) =>
    (...args) => {
      try {
        return callback(...args);
      } catch (error) {
        queueImmediate(() => {
          throw error;
        }, undefined);
      }
    };

  const timer =
    (repeat) =>
    (callback, delay, ...args) => {
      checkCallback(callback);
      return core.createTimer(
        reportingLater(inContext(callback)),
        delay,
        args.length > 0 ? args : undefined,
        repeat,
        true,
        false,
      );
    };

  const clearTimer = (handle) => {
    if (handle !== null && typeof handle === 'object' && '_timerId' in handle) {
      core.cancelTimer(handle);
    }
  };

  const setImmediate = (callback, ...args) => {
    checkCallback(callback);
    return queueImmediate(inContext(callback), args.length > 0 ? args : undefined);
  };

  const clearImmediate = (immediate) => {
    if (immediate !== null && typeof immediate === 'object') {
      core.clearImmediate(immediate);
    }
  };

  /** Queues `callback` before promise jobs, as Node's `process.nextTick` does. */
  const nextTick = (callback, ...args) => {
    checkCallback(callback);
    core.queueNextTick({
      callback,
      args: args.length > 0 ? args : undefined,
      snapshot: core.getAsyncContext(),
    });
  };

  globalThis.setTimeout = timer(false);
  globalThis.setInterval = timer(true);
  globalThis.clearTimeout = clearTimer;
  globalThis.clearInterval = clearTimer;
  globalThis.setImmediate = setImmediate;
  globalThis.clearImmediate = clearImmediate;

  internal.nextTick = nextTick;
})(globalThis.Deno.core, globalThis[Symbol.for('compact-engine.internal')]);
