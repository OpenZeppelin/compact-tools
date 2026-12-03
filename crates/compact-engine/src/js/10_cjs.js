// CommonJS: `require`, the module wrapper and the module cache. Resolution and the format
// check run in Rust with the `require` conditions. A module is cached before its body
// runs, so a `require` cycle sees the partial `module.exports`.
// biome-ignore lint/suspicious/noRedundantUseStrict: the engine runs this file as a classic script
'use strict';

((core, internal) => {
  const ops = core.ops;
  const cache = new Map();
  const params = ['exports', 'require', 'module', '__filename', '__dirname'];

  const dirname = (path) => {
    const slash = path.lastIndexOf('/');
    return slash <= 0 ? '/' : path.slice(0, slash);
  };

  /** The source at `path` without a leading BOM, which Node skips. */
  const readSource = (path) => {
    const source = ops.op_engine_read_source(path);
    return source.charCodeAt(0) === 0xfeff ? source.slice(1) : source;
  };

  const loadJson = (path) => {
    const cached = cache.get(path);
    if (cached) {
      return cached.exports;
    }
    const source = readSource(path);
    let exports;
    try {
      exports = JSON.parse(source);
    } catch (error) {
      error.message = `${path}: ${error.message}`;
      throw error;
    }
    cache.set(path, { id: path, filename: path, loaded: true, exports });
    return exports;
  };

  const requireFrom = (url) => (specifier) => {
    const target = ops.op_engine_require(String(specifier), url);
    switch (target.format) {
      case 'builtin':
        return internal.builtin(target.path, target.exports);
      case 'json':
        return loadJson(target.path);
      default:
        return loadCjs(target.path, target.url);
    }
  };

  /** Runs the CommonJS file at `path` once and returns its `module.exports`. */
  const loadCjs = (path, url) => {
    const cached = cache.get(path);
    if (cached) {
      return cached.exports;
    }
    let source = readSource(path);
    if (source.startsWith('#!')) {
      // A comment of the same length keeps every position.
      source = `//${source.slice(2)}`;
    }
    const [wrapper, error] = core.compileFunction(
      source,
      url,
      undefined,
      params,
    );
    if (error) {
      throw error.thrown;
    }
    const dir = dirname(path);
    const module = {
      id: path,
      path: dir,
      filename: path,
      loaded: false,
      exports: {},
    };
    cache.set(path, module);
    try {
      wrapper.call(
        module.exports,
        module.exports,
        requireFrom(url),
        module,
        path,
        dir,
      );
    } catch (thrown) {
      cache.delete(path);
      throw thrown;
    }
    module.loaded = true;
    return module.exports;
  };

  internal.loadCjs = loadCjs;
})(globalThis.Deno.core, globalThis[Symbol.for('compact-engine.internal')]);
