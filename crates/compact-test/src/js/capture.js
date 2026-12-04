// Runs before the engine's bootstrap. Publishes the runner's op wrappers under a global
// that specs can read but neither replace nor delete.
((core) => {
  const ops = core.ops;
  const mocks = new Map();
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
    /** A line diff of two renderings, expected first. */
    diff(expected, received) {
      return ops.op_ct_diff(expected, received);
    },
  };
  Object.defineProperty(globalThis, Symbol.for('compact-test.internal'), {
    value: Object.freeze(internal),
  });
})(Deno.core);
