// Runs last. Removes the globals that reach deno_core or are not in Node, then freezes the
// registry so user code cannot swap a shim.
// biome-ignore lint/suspicious/noRedundantUseStrict: the engine runs this file as a classic script
'use strict';

((internal) => {
  delete globalThis.Deno;
  delete globalThis.__bootstrap;
  delete globalThis.Temporal;
  Object.freeze(internal);
})(globalThis[Symbol.for('compact-engine.internal')]);
