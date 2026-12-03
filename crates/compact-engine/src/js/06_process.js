// process: what the builder configured, the build target, a fixed Node version, and
// stream writes through the console. Listeners are accepted and never fire; exiting and
// signalling belong to the embedder.
// biome-ignore lint/suspicious/noRedundantUseStrict: the engine runs this file as a classic script
'use strict';

((core, internal) => {
  const ops = core.ops;
  const { config } = internal;

  const streamWriter = (isErr) => (chunk, encoding, callback) => {
    const text =
      typeof chunk === 'string'
        ? chunk
        : internal.Buffer.from(chunk).toString(
            typeof encoding === 'string' ? encoding : 'utf8',
          );
    internal.print(text, isErr);
    const done = typeof encoding === 'function' ? encoding : callback;
    if (typeof done === 'function') {
      internal.nextTick(done);
    }
    return true;
  };

  const NANOS_PER_SECOND = 1_000_000_000n;

  const hrtime = (previous) => {
    let now = ops.op_engine_hrtime();
    if (Array.isArray(previous)) {
      now -= BigInt(previous[0]) * NANOS_PER_SECOND + BigInt(previous[1] ?? 0);
    }
    return [Number(now / NANOS_PER_SECOND), Number(now % NANOS_PER_SECOND)];
  };
  hrtime.bigint = () => ops.op_engine_hrtime();

  // Node stores every `process.env` value as a string; a symbol, as key or value,
  // throws. A template literal throws Node's TypeError for a symbol.
  const env = new Proxy(
    { ...config.env },
    {
      set(target, name, value) {
        target[`${name}`] = `${value}`;
        return true;
      },
      defineProperty(target, name, descriptor) {
        return Reflect.defineProperty(
          target,
          `${name}`,
          'value' in descriptor
            ? { ...descriptor, value: `${descriptor.value}` }
            : descriptor,
        );
      },
    },
  );

  const process = {
    env,
    argv: ['node', ...config.argv],
    platform: config.platform,
    arch: config.arch,
    version: 'v24.15.0',
    versions: { node: '24.15.0' },
    release: { name: 'node' },
    cwd: () => config.cwd,
    nextTick: internal.nextTick,
    stdout: { fd: 1, isTTY: false, write: streamWriter(false) },
    stderr: { fd: 2, isTTY: false, write: streamWriter(true) },
    hrtime,
    memoryUsage: () => ({
      rss: 0,
      heapTotal: 0,
      heapUsed: 0,
      external: 0,
      arrayBuffers: 0,
    }),
    emitWarning(warning, type) {
      const name =
        typeof type === 'string' ? type : (warning?.name ?? 'Warning');
      const message = warning?.message ?? String(warning);
      internal.print(`${name}: ${message}\n`, true);
    },
    on() {
      return process;
    },
    once() {
      return process;
    },
    off() {
      return process;
    },
    emit() {
      return false;
    },
  };
  for (const name of ['exit', 'abort', 'kill', 'chdir']) {
    process[name] = internal.inert(`process.${name}`);
  }
  Object.defineProperty(process, 'exitCode', {
    enumerable: true,
    get() {
      internal.record('inert', 'process.exitCode');
      return undefined;
    },
    set() {
      internal.record('inert', 'process.exitCode');
      throw internal.codedError(
        Error,
        'ERR_ENGINE_UNAVAILABLE',
        'compact-engine: process.exitCode is not available',
      );
    },
  });

  let mainSet = false;
  /** Puts the main module's path at `process.argv[1]`, as Node does. */
  internal.setMainPath = (path) => {
    if (mainSet) {
      process.argv[1] = path;
    } else {
      process.argv.splice(1, 0, path);
      mainSet = true;
    }
  };

  globalThis.process = process;
  globalThis.global = globalThis;
  internal.process = process;
})(globalThis.Deno.core, globalThis[Symbol.for('compact-engine.internal')]);
