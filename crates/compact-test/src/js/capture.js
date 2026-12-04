// Runs before the engine's bootstrap. Publishes the runner's op wrappers under a global
// that specs can read but neither replace nor delete, and routes every uncaught
// exception and unhandled rejection to Rust, which attaches the running test.
((core) => {
  const ops = core.ops;
  const mocks = new Map();
  const StringCtor = String;

  /** An error as the ops carry it; each field is read on its own, any may throw. */
  const serialize = (error) => {
    const payload = { name: 'Error', message: '', stack: null, diff: null };
    const isObject =
      error !== null &&
      (typeof error === 'object' || typeof error === 'function');
    if (!isObject) {
      try {
        payload.message = StringCtor(error);
      } catch {
        payload.message = '<unprintable value>';
      }
      return payload;
    }
    try {
      if (typeof error.name === 'string' && error.name !== '') {
        payload.name = error.name;
      }
    } catch {}
    try {
      const message = error.message;
      payload.message =
        typeof message === 'string' ? message : StringCtor(error);
    } catch {
      payload.message = '<unprintable value>';
    }
    try {
      if (typeof error.stack === 'string') payload.stack = error.stack;
    } catch {}
    return payload;
  };

  const internal = {
    /** Registers a `vi.mock` value; Rust writes the facade or refuses. */
    mock(specifier, value, names) {
      ops.op_ct_mock(specifier, names);
      mocks.set(specifier, value);
    },
    /** What a mock facade exports from. */
    mockValue(specifier) {
      return mocks.get(specifier);
    },
    /** Starts timing a test body or hook; `test` is -1 outside a test. */
    enter(test, timeout, hook) {
      ops.op_ct_enter(test, timeout, hook);
    },
    /** Stops timing and returns the elapsed milliseconds, measured in Rust. */
    leave() {
      return ops.op_ct_leave();
    },
    plan(plan) {
      ops.op_ct_plan(plan);
    },
    result(outcome) {
      ops.op_ct_result(outcome);
    },
    suiteError(error) {
      ops.op_ct_suite_error(error);
    },
    /** Reports an error no code handled; `kind` is `exception` or `rejection`. */
    unhandled(error, kind) {
      ops.op_ct_unhandled(serialize(error), kind);
    },
    /** A line diff of two renderings, expected first. */
    diff(expected, received) {
      return ops.op_ct_diff(expected, received);
    },
  };
  core.setReportExceptionCallback((error) => {
    internal.unhandled(error, 'exception');
  });
  core.setUnhandledPromiseRejectionHandler((_promise, reason) => {
    internal.unhandled(reason, 'rejection');
    return true;
  });
  Object.defineProperty(globalThis, Symbol.for('compact-test.internal'), {
    value: Object.freeze(internal),
  });
})(Deno.core);
