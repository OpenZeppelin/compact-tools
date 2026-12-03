// Builds the engine's internal registry. The registry holds shim objects and helpers,
// never deno_core itself: user code can read it, and only the closures here see `core`.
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
  };

  Object.defineProperty(globalThis, Symbol.for('compact-engine.internal'), {
    value: internal,
    enumerable: false,
  });
})(globalThis.Deno.core);
