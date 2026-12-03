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

  /** `callback` bound to the async context current now; `this` passes through. */
  const inContext = (callback) => {
    const snapshot = core.getAsyncContext();
    return function (...args) {
      const previous = core.getAsyncContext();
      core.setAsyncContext(snapshot);
      try {
        return Reflect.apply(callback, this, args);
      } finally {
        core.setAsyncContext(previous);
      }
    };
  };

  // Handles deno_core made. Methods on any other object do nothing, so a forged handle
  // cannot unbalance the event loop's ref counts.
  const timeouts = new WeakSet();
  const unrefed = new WeakSet();
  const immediates = new WeakSet();

  const unavailable = (name) =>
    codedError(
      Error,
      'ERR_ENGINE_UNAVAILABLE',
      `compact-engine: ${name} is not available`,
    );

  /** A timer handle: an unref'd one does not keep the event loop running. */
  class Timeout {
    ref() {
      if (timeouts.has(this)) {
        core.refTimer(this);
        unrefed.delete(this);
      }
      return this;
    }

    unref() {
      if (timeouts.has(this)) {
        core.unrefTimer(this);
        unrefed.add(this);
      }
      return this;
    }

    hasRef() {
      return !unrefed.has(this);
    }

    /** Restarts a pending timer. One that already fired throws; Node restarts it. */
    refresh() {
      if (timeouts.has(this) && this._destroyed) {
        if (this._onTimeout) {
          throw unavailable('refresh of a timer that already fired');
        }
      } else if (timeouts.has(this)) {
        core.refreshTimer(this);
      }
      return this;
    }

    close() {
      clearTimer(this);
      return this;
    }
  }

  class Immediate {
    ref() {
      if (immediates.has(this) && this[core.kRefed] === false) {
        this[core.kRefed] = true;
        core.immediateRefCount(true);
      }
      return this;
    }

    unref() {
      if (immediates.has(this) && this[core.kRefed] === true) {
        this[core.kRefed] = false;
        core.immediateRefCount(false);
      }
      return this;
    }

    /** False once the immediate ran or was cleared, as in Node. */
    hasRef() {
      return this[core.kRefed] === true;
    }
  }

  const queueImmediate = (onImmediate, args) => {
    const immediate = Object.setPrototypeOf(
      {
        _onImmediate: onImmediate,
        _argv: args,
        _idleNext: null,
        _idlePrev: null,
        _destroyed: false,
      },
      Immediate.prototype,
    );
    immediate[core.kRefed] = true;
    immediates.add(immediate);
    core.immediateRefCount(true);
    core.queueImmediate(immediate);
    return immediate;
  };

  /**
   * `callback` whose exception is rethrown from an immediate. Thrown inside deno_core's
   * timer processing, it would end that processing before its bookkeeping, and no timer
   * would fire again.
   */
  const reportingLater = (callback) =>
    function (...args) {
      try {
        return Reflect.apply(callback, this, args);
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
      const handle = core.createTimer(
        reportingLater(inContext(callback)),
        delay,
        args.length > 0 ? args : undefined,
        repeat,
        true,
        false,
      );
      timeouts.add(handle);
      return Object.setPrototypeOf(handle, Timeout.prototype);
    };

  const clearTimer = (handle) => {
    if (handle !== null && typeof handle === 'object' && '_timerId' in handle) {
      core.cancelTimer(handle);
    }
  };

  const setImmediate = (callback, ...args) => {
    checkCallback(callback);
    return queueImmediate(
      inContext(callback),
      args.length > 0 ? args : undefined,
    );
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
