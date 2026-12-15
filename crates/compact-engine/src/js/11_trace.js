// With tracing on: count each builtin module use, each touch of an inert stand-in and
// each read of a web global the engine does not define. Off, nothing here runs.
// biome-ignore lint/suspicious/noRedundantUseStrict: the engine runs this file as a classic script
'use strict';

((core, internal) => {
  if (!internal.config.trace) {
    return;
  }
  const ops = core.ops;

  internal.record = (kind, capability) => {
    ops.op_engine_trace(kind, capability);
  };

  const absentGlobals = [
    'AbortController',
    'AbortSignal',
    'Blob',
    'BroadcastChannel',
    'CompressionStream',
    'CustomEvent',
    'DecompressionStream',
    'Event',
    'EventTarget',
    'File',
    'FormData',
    'Headers',
    'MessageChannel',
    'ReadableStream',
    'Request',
    'Response',
    'SubtleCrypto',
    'TransformStream',
    'URLPattern',
    'URLSearchParams',
    'WebSocket',
    'WritableStream',
    'fetch',
    'navigator',
  ];
  for (const name of absentGlobals) {
    if (name in globalThis) {
      continue;
    }
    Object.defineProperty(globalThis, name, {
      configurable: true,
      get() {
        internal.record('absent', name);
        return undefined;
      },
    });
  }
})(globalThis.Deno.core, globalThis[Symbol.for('compact-engine.internal')]);
