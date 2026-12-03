// Runs last. Removes the globals that reach deno_core or are not in Node, then freezes the
// registry so user code cannot swap a shim.
((internal) => {
  delete globalThis.Deno;
  delete globalThis.__bootstrap;
  delete globalThis.Temporal;
  Object.freeze(internal);
})(globalThis[Symbol.for('compact-engine.internal')]);
