// The node:* shims and the module objects the builtin facades and `require` return. A
// shim has only the members the host table lists; every other Node export name of the
// module is an inert stand-in that throws when called.
// biome-ignore lint/suspicious/noRedundantUseStrict: the engine runs this file as a classic script
'use strict';

((core, internal) => {
  const ops = core.ops;
  const { codedError, config, describe } = internal;

  const checkString = (value, name) => {
    if (typeof value !== 'string') {
      throw codedError(
        TypeError,
        'ERR_INVALID_ARG_TYPE',
        `The "${name}" argument must be of type string. ${describe(value)}`,
      );
    }
  };

  // path: POSIX only.

  /** Resolves `.` and `..` segments; `..` above the start is kept when `aboveRoot`. */
  const normalizeSegments = (text, aboveRoot) => {
    const out = [];
    for (const segment of text.split('/')) {
      if (segment === '' || segment === '.') {
        continue;
      }
      if (segment !== '..') {
        out.push(segment);
      } else if (out.length > 0 && out[out.length - 1] !== '..') {
        out.pop();
      } else if (aboveRoot) {
        out.push('..');
      }
    }
    return out.join('/');
  };

  const normalize = (text) => {
    checkString(text, 'path');
    if (text === '') {
      return '.';
    }
    const isAbsolute = text.startsWith('/');
    let out = normalizeSegments(text, !isAbsolute);
    if (out === '' && !isAbsolute) {
      out = '.';
    }
    if (out !== '' && text.endsWith('/')) {
      out += '/';
    }
    return isAbsolute ? `/${out}` : out;
  };

  const join = (...parts) => {
    for (const part of parts) {
      checkString(part, 'path');
    }
    const joined = parts.filter((part) => part !== '').join('/');
    return joined === '' ? '.' : normalize(joined);
  };

  /** Right to left until a part is absolute; `process.cwd()` when none is. */
  const resolve = (...parts) => {
    let resolved = '';
    let isAbsolute = false;
    for (let index = parts.length - 1; index >= -1 && !isAbsolute; index -= 1) {
      const part = index >= 0 ? parts[index] : internal.process.cwd();
      checkString(part, `paths[${index}]`);
      if (part !== '') {
        resolved = `${part}/${resolved}`;
        isAbsolute = part.startsWith('/');
      }
    }
    const out = normalizeSegments(resolved, !isAbsolute);
    if (isAbsolute) {
      return `/${out}`;
    }
    return out === '' ? '.' : out;
  };

  const trimTrailingSlashes = (text) => text.replace(/\/+$/, '');

  /** Up to the last separator; a leading `//` is kept, as in Node. */
  const dirname = (text) => {
    checkString(text, 'path');
    if (text === '') {
      return '.';
    }
    const hasRoot = text.startsWith('/');
    const slash = trimTrailingSlashes(text).lastIndexOf('/');
    if (slash <= 0) {
      return hasRoot ? '/' : '.';
    }
    if (hasRoot && slash === 1) {
      return '//';
    }
    return text.slice(0, slash);
  };

  /**
   * The last segment, `suffix` removed unless it is the whole segment. Node's edge
   * cases hold: a suffix equal to the path gives `''`, and one longer than the segment
   * that still matches its end keeps the trailing slashes.
   */
  const basename = (text, suffix) => {
    checkString(text, 'path');
    if (suffix !== undefined) {
      checkString(suffix, 'suffix');
    }
    const trimmed = trimTrailingSlashes(text);
    const start = trimmed.lastIndexOf('/') + 1;
    if (suffix === undefined || suffix === '' || suffix.length > text.length) {
      return trimmed.slice(start);
    }
    if (suffix === text) {
      return '';
    }
    const segment = trimmed.slice(start);
    let matched = 0;
    while (
      matched < suffix.length &&
      matched < segment.length &&
      segment[segment.length - 1 - matched] ===
        suffix[suffix.length - 1 - matched]
    ) {
      matched += 1;
    }
    let end = text.length;
    if (matched === suffix.length) {
      end = trimmed.length - suffix.length;
      if (end === start) {
        end = trimmed.length;
      }
    } else if (matched < segment.length) {
      end = trimmed.length;
    }
    return text.slice(start, end);
  };

  const extname = (text) => {
    const base = basename(text);
    const dot = base.lastIndexOf('.');
    return dot <= 0 || base === '..' ? '' : base.slice(dot);
  };

  const isAbsolute = (text) => {
    checkString(text, 'path');
    return text.startsWith('/');
  };

  const relative = (from, to) => {
    checkString(from, 'from');
    checkString(to, 'to');
    const fromParts = resolve(from).split('/').filter(Boolean);
    const toParts = resolve(to).split('/').filter(Boolean);
    let common = 0;
    while (
      common < fromParts.length &&
      common < toParts.length &&
      fromParts[common] === toParts[common]
    ) {
      common += 1;
    }
    return [
      ...fromParts.slice(common).map(() => '..'),
      ...toParts.slice(common),
    ].join('/');
  };

  const parse = (text) => {
    checkString(text, 'path');
    const root = text.startsWith('/') ? '/' : '';
    const trimmed = trimTrailingSlashes(text);
    const slash = trimmed.lastIndexOf('/');
    let dir = '';
    if (slash === 0 || (slash === -1 && root === '/')) {
      dir = '/';
    } else if (slash > 0) {
      dir = trimmed.slice(0, slash);
    }
    const base = basename(text);
    // Node gives `/..` the extension `.`, though `extname('/..')` is empty.
    const ext = slash === 0 && base === '..' ? '.' : extname(text);
    const name = ext === '' ? base : base.slice(0, base.length - ext.length);
    return { root, dir, base, ext, name };
  };

  const format = (parts) => {
    if (parts === null || typeof parts !== 'object') {
      throw codedError(
        TypeError,
        'ERR_INVALID_ARG_TYPE',
        `The "pathObject" argument must be of type object. ${describe(parts)}`,
      );
    }
    const dir = parts.dir || parts.root;
    let ext = parts.ext ?? '';
    if (ext !== '' && !ext.startsWith('.')) {
      ext = `.${ext}`;
    }
    const base = parts.base || `${parts.name ?? ''}${ext}`;
    if (!dir) {
      return base;
    }
    return dir === parts.root ? `${dir}${base}` : `${dir}/${base}`;
  };

  const path = {
    sep: '/',
    delimiter: ':',
    normalize,
    join,
    resolve,
    dirname,
    basename,
    extname,
    isAbsolute,
    relative,
    parse,
    format,
    win32: internal.inert('node:path.win32'),
  };
  path.posix = path;

  // url.

  const fileURLToPath = (input) => {
    const url = typeof input === 'string' ? new internal.URL(input) : input;
    if (!(url instanceof internal.URL)) {
      throw codedError(
        TypeError,
        'ERR_INVALID_ARG_TYPE',
        `The "path" argument must be of type string or an instance of URL. ${describe(input)}`,
      );
    }
    if (url.protocol !== 'file:') {
      throw codedError(
        TypeError,
        'ERR_INVALID_URL_SCHEME',
        'The URL must be of scheme file',
      );
    }
    if (url.hostname !== '' && url.hostname !== 'localhost') {
      throw codedError(
        TypeError,
        'ERR_INVALID_FILE_URL_HOST',
        `File URL host must be "localhost" or empty on ${config.platform}`,
      );
    }
    if (/%2f/i.test(url.pathname)) {
      throw codedError(
        TypeError,
        'ERR_INVALID_FILE_URL_PATH',
        'File URL path must not include encoded / characters',
      );
    }
    return decodeURIComponent(url.pathname);
  };

  // Characters the URL parser would read as syntax, or drop, in a path.
  const pathEscapes = [
    [/%/g, '%25'],
    [/\\/g, '%5C'],
    [/\n/g, '%0A'],
    [/\r/g, '%0D'],
    [/\t/g, '%09'],
    [/#/g, '%23'],
    [/\?/g, '%3F'],
  ];

  const pathToFileURL = (text) => {
    checkString(text, 'path');
    let resolved = resolve(text);
    if (text.endsWith('/') && resolved !== '/') {
      resolved += '/';
    }
    for (const [pattern, replacement] of pathEscapes) {
      resolved = resolved.replace(pattern, replacement);
    }
    return new internal.URL(`file://${resolved}`);
  };

  const url = { URL: internal.URL, fileURLToPath, pathToFileURL };

  // fs: reads only. Relative paths resolve against the configured cwd.

  const errnos = {
    ENOENT: -2,
    EIO: -5,
    EACCES: -13,
    ENOTDIR: -20,
    EISDIR: -21,
    ELOOP: -40,
  };

  const toPath = (value) => {
    if (typeof value === 'string') {
      return value;
    }
    if (value instanceof internal.URL) {
      return fileURLToPath(value);
    }
    if (value instanceof Uint8Array) {
      return internal.Buffer.from(value).toString('utf8');
    }
    throw codedError(
      TypeError,
      'ERR_INVALID_ARG_TYPE',
      `The "path" argument must be of type string or an instance of Buffer or URL. ${describe(value)}`,
    );
  };

  const absolute = (given) =>
    given.startsWith('/') ? given : `${config.cwd}/${given}`;

  const unavailable = (name) =>
    codedError(
      Error,
      'ERR_ENGINE_UNAVAILABLE',
      `compact-engine: ${name} is not available`,
    );

  /**
   * Runs a file op on `given`, decorating its errno error as Node does. An empty path
   * names no file, as in Node; only `realpath` resolves it to the cwd.
   */
  const fsCall = (syscall, given, run) => {
    const full = absolute(given);
    try {
      if (given === '' && syscall !== 'realpath') {
        throw codedError(
          Error,
          'ENOENT',
          `ENOENT: no such file or directory, ${syscall} ''`,
        );
      }
      return run(full);
    } catch (error) {
      if (error.code in errnos) {
        error.message = error.message.replace(`'${full}'`, `'${given}'`);
        error.errno = errnos[error.code];
        error.syscall = syscall;
        error.path = given;
      }
      throw error;
    }
  };

  const encodingOption = (options) =>
    typeof options === 'string' ? options : options?.encoding;

  class Dirent {
    #kind;

    constructor(name, kind, parentPath) {
      this.name = name;
      this.parentPath = parentPath;
      this.#kind = kind;
    }

    isFile() {
      return this.#kind === 'file';
    }

    isDirectory() {
      return this.#kind === 'directory';
    }

    isSymbolicLink() {
      return this.#kind === 'symlink';
    }
  }

  class Stats {
    #kind;

    constructor({ kind, size, mtimeMs }) {
      this.#kind = kind;
      this.size = size;
      this.mtimeMs = mtimeMs;
      this.mtime = new Date(Math.round(mtimeMs));
    }

    isFile() {
      return this.#kind === 'file';
    }

    isDirectory() {
      return this.#kind === 'directory';
    }

    isSymbolicLink() {
      return this.#kind === 'symlink';
    }
  }

  const stat = (syscall, follow) => (file, options) => {
    if (options?.bigint) {
      throw unavailable(`node:fs.${syscall}Sync({ bigint: true })`);
    }
    try {
      return new Stats(
        fsCall(syscall, toPath(file), (full) =>
          ops.op_engine_fs_stat(full, follow),
        ),
      );
    } catch (error) {
      if (error.code === 'ENOENT' && options?.throwIfNoEntry === false) {
        return undefined;
      }
      throw error;
    }
  };

  const fs = {
    readFileSync(file, options) {
      const encoding = encodingOption(options);
      const given = toPath(file);
      if (encoding === 'utf8' || encoding === 'utf-8') {
        return fsCall('open', given, (full) =>
          ops.op_engine_fs_read_text(full),
        );
      }
      const bytes = fsCall('open', given, (full) =>
        ops.op_engine_fs_read(full),
      );
      const buffer = internal.Buffer.from(
        bytes.buffer,
        bytes.byteOffset,
        bytes.byteLength,
      );
      return encoding ? buffer.toString(encoding) : buffer;
    },
    existsSync(file) {
      try {
        const given = toPath(file);
        return given !== '' && ops.op_engine_fs_exists(absolute(given));
      } catch {
        return false;
      }
    },
    /** `recursive` walks breadth first, following symlinked directories by name only. */
    readdirSync(file, options) {
      if (options?.encoding === 'buffer') {
        throw unavailable("node:fs.readdirSync({ encoding: 'buffer' })");
      }
      const base = toPath(file);
      const read = (dir) =>
        fsCall('scandir', dir, (full) => ops.op_engine_fs_readdir(full));
      const withFileTypes = Boolean(options?.withFileTypes);
      if (!options?.recursive) {
        const entries = read(base);
        return withFileTypes
          ? entries.map(({ name, kind }) => new Dirent(name, kind, base))
          : entries.map(({ name }) => name);
      }
      const isDirectory = (target) => {
        try {
          return (
            ops.op_engine_fs_stat(absolute(target), true).kind === 'directory'
          );
        } catch {
          return false;
        }
      };
      const results = [];
      const queue = [base];
      for (let index = 0; index < queue.length; index += 1) {
        const dir = queue[index];
        for (const { name, kind } of read(dir)) {
          const child = path.join(dir, name);
          if (withFileTypes) {
            results.push(new Dirent(name, kind, dir));
          } else {
            results.push(path.relative(base, child));
          }
          if (withFileTypes ? kind === 'directory' : isDirectory(child)) {
            queue.push(child);
          }
        }
      }
      return results;
    },
    statSync: stat('stat', true),
    lstatSync: stat('lstat', false),
    realpathSync(file) {
      return fsCall('realpath', toPath(file), (full) =>
        ops.op_engine_fs_realpath(full),
      );
    },
  };

  // crypto, os, util and the rest.

  const randomBytes = (size, callback) => {
    if (!Number.isInteger(size) || size < 0 || size > 2 ** 31 - 1) {
      throw codedError(
        RangeError,
        'ERR_OUT_OF_RANGE',
        `The value of "size" is out of range. It must be >= 0 && <= 2147483647. Received ${size}`,
      );
    }
    const buffer = internal.fillRandom(internal.Buffer.alloc(size));
    if (typeof callback === 'function') {
      internal.nextTick(callback, null, buffer);
      return undefined;
    }
    return buffer;
  };

  const crypto = {
    // Through the global object, as in Node: a wrapper installed on it sees this call.
    getRandomValues: (array) => internal.crypto.getRandomValues(array),
    randomBytes,
    randomUUID: internal.randomUUID,
    webcrypto: internal.crypto,
  };

  const os = {
    EOL: '\n',
    tmpdir: () => {
      const dir = config.env.TMPDIR || '/tmp';
      return dir.length > 1 ? trimTrailingSlashes(dir) : dir;
    },
    platform: () => config.platform,
    homedir: () => config.env.HOME ?? '',
  };

  const inspect = (value) => internal.inspect(value);
  inspect.custom = Symbol.for('nodejs.util.inspect.custom');

  const checkFunction = (value, name) => {
    if (typeof value !== 'function') {
      throw codedError(
        TypeError,
        'ERR_INVALID_ARG_TYPE',
        `The "${name}" argument must be of type function. ${describe(value)}`,
      );
    }
  };

  const promisifyCustom = Symbol.for('nodejs.util.promisify.custom');
  const promisify = (original) => {
    checkFunction(original, 'original');
    if (typeof original[promisifyCustom] === 'function') {
      return original[promisifyCustom];
    }
    return function (...args) {
      return new Promise((resolve, reject) => {
        original.call(this, ...args, (error, value) =>
          error ? reject(error) : resolve(value),
        );
      });
    };
  };
  promisify.custom = promisifyCustom;

  const util = {
    inspect,
    inherits(child, parent) {
      checkFunction(child, 'ctor');
      checkFunction(parent, 'superCtor');
      Object.defineProperty(child, 'super_', {
        value: parent,
        writable: true,
        configurable: true,
      });
      Object.setPrototypeOf(child.prototype, parent.prototype);
    },
    promisify,
    deprecate: (fn) => fn,
    debuglog: () => () => {},
    format: (...args) => internal.format(args),
    TextEncoder: globalThis.TextEncoder,
    TextDecoder: globalThis.TextDecoder,
    types: { isUint8Array: (value) => value instanceof Uint8Array },
  };

  // events: the module is the EventEmitter function itself, as in Node, so
  // `class X extends require('events')` and `EventEmitter.call(this)` both work.
  //
  // Instance: `on`/`addListener`, `prependListener`, `once`, `prependOnceListener`,
  // `off`/`removeListener`, `removeAllListeners`, `emit`, `listeners`, `rawListeners`,
  // `listenerCount`, `eventNames`, `setMaxListeners`, `getMaxListeners`, with the
  // `newListener` and `removeListener` events and the leak warning.
  // Static: `EventEmitter`, `defaultMaxListeners`, `errorMonitor`, `captureRejectionSymbol`,
  // `captureRejections` (always false), `usingDomains`. Other exports are inert.
  // Listeners live under a symbol, so Node's `_events` fields are absent.

  const listenerTable = Symbol('compact-engine.events');
  const errorMonitor = Symbol('events.errorMonitor');
  let defaultMaxListeners = 10;

  const checkMaxListeners = (value, name) => {
    if (typeof value !== 'number') {
      throw codedError(
        TypeError,
        'ERR_INVALID_ARG_TYPE',
        `The "${name}" argument must be of type number. ${describe(value)}`,
      );
    }
    if (value < 0 || Number.isNaN(value)) {
      throw codedError(
        RangeError,
        'ERR_OUT_OF_RANGE',
        `The value of "${name}" is out of range. It must be >= 0. Received ${value}`,
      );
    }
  };

  /** The listener state of `emitter`, made on first use so `Object.create` emitters work. */
  const eventState = (emitter) => {
    if (!Object.hasOwn(emitter, listenerTable)) {
      Object.defineProperty(emitter, listenerTable, {
        value: { events: Object.create(null), max: undefined },
        configurable: true,
      });
    }
    return emitter[listenerTable];
  };

  const unwrap = (listener) => listener.listener ?? listener;

  const addListener = (emitter, name, listener, prepend) => {
    checkFunction(listener, 'listener');
    const state = eventState(emitter);
    if (state.events.newListener !== undefined) {
      emitter.emit('newListener', name, unwrap(listener));
    }
    state.events[name] ??= [];
    const list = state.events[name];
    if (prepend) {
      list.unshift(listener);
    } else {
      list.push(listener);
    }
    const max = state.max ?? defaultMaxListeners;
    if (max > 0 && list.length > max && !list.warned) {
      list.warned = true;
      const warning = new Error(
        `Possible EventEmitter memory leak detected. ${list.length} ${String(name)} listeners added to [${emitter.constructor?.name}]. MaxListeners is ${max}. Use emitter.setMaxListeners() to increase limit`,
      );
      warning.name = 'MaxListenersExceededWarning';
      Object.assign(warning, { emitter, type: name, count: list.length });
      internal.process.emitWarning(warning);
    }
    return emitter;
  };

  /** A listener that removes itself before its first call; `listener` holds the original. */
  const onceWrapper = (emitter, name, listener) => {
    let fired = false;
    const wrapper = (...args) => {
      if (fired) {
        return undefined;
      }
      fired = true;
      emitter.removeListener(name, wrapper);
      return Reflect.apply(listener, emitter, args);
    };
    wrapper.listener = listener;
    return wrapper;
  };

  /** The `Unhandled error. (…)` text Node gives a non-`Error` value. */
  const describeUnhandled = (value) =>
    typeof value === 'string' ? `'${value}'` : internal.inspect(value);

  function EventEmitter(options) {
    if (options?.captureRejections) {
      throw codedError(
        Error,
        'ERR_ENGINE_UNAVAILABLE',
        'compact-engine: node:events.captureRejections is not available',
      );
    }
    eventState(this);
  }

  const emitterMethods = {
    setMaxListeners(count) {
      checkMaxListeners(count, 'setMaxListeners');
      eventState(this).max = count;
      return this;
    },
    getMaxListeners() {
      return eventState(this).max ?? defaultMaxListeners;
    },
    emit(name, ...args) {
      const { events } = eventState(this);
      if (name === 'error') {
        if (events[errorMonitor] !== undefined) {
          this.emit(errorMonitor, ...args);
        }
        if (events.error === undefined) {
          const [error] = args;
          if (error instanceof Error) {
            throw error;
          }
          const unhandled = codedError(
            Error,
            'ERR_UNHANDLED_ERROR',
            `Unhandled error. (${describeUnhandled(error)})`,
          );
          unhandled.context = error;
          throw unhandled;
        }
      }
      const list = events[name];
      if (list === undefined) {
        return false;
      }
      // A copy, so listeners added or removed during the emit take effect next time.
      for (const listener of [...list]) {
        Reflect.apply(listener, this, args);
      }
      return true;
    },
    addListener(name, listener) {
      return addListener(this, name, listener, false);
    },
    prependListener(name, listener) {
      return addListener(this, name, listener, true);
    },
    once(name, listener) {
      checkFunction(listener, 'listener');
      return addListener(this, name, onceWrapper(this, name, listener), false);
    },
    prependOnceListener(name, listener) {
      checkFunction(listener, 'listener');
      return addListener(this, name, onceWrapper(this, name, listener), true);
    },
    /** Removes the most recently added match, as Node does. */
    removeListener(name, listener) {
      checkFunction(listener, 'listener');
      const { events } = eventState(this);
      const list = events[name];
      if (list === undefined) {
        return this;
      }
      const index = list.findLastIndex(
        (entry) => entry === listener || entry.listener === listener,
      );
      if (index === -1) {
        return this;
      }
      const [removed] = list.splice(index, 1);
      if (list.length === 0) {
        delete events[name];
      }
      if (events.removeListener !== undefined) {
        this.emit('removeListener', name, unwrap(removed));
      }
      return this;
    },
    /** With no argument, `removeListener` listeners go last so they see every removal. */
    removeAllListeners(...names) {
      const state = eventState(this);
      const targets =
        names.length === 0 ? Reflect.ownKeys(state.events) : [names[0]];
      if (state.events.removeListener === undefined) {
        for (const name of targets) {
          delete state.events[name];
        }
        return this;
      }
      const ordered = [
        ...targets.filter((name) => name !== 'removeListener'),
        ...targets.filter((name) => name === 'removeListener'),
      ];
      for (const name of ordered) {
        const list = state.events[name] ?? [];
        for (let index = list.length - 1; index >= 0; index -= 1) {
          this.removeListener(name, list[index]);
        }
      }
      return this;
    },
    listeners(name) {
      return (eventState(this).events[name] ?? []).map(unwrap);
    },
    rawListeners(name) {
      return [...(eventState(this).events[name] ?? [])];
    },
    listenerCount(name, listener) {
      const list = eventState(this).events[name] ?? [];
      if (listener == null) {
        return list.length;
      }
      return list.filter(
        (entry) => entry === listener || entry.listener === listener,
      ).length;
    },
    eventNames() {
      return Reflect.ownKeys(eventState(this).events);
    },
  };
  Object.assign(EventEmitter.prototype, emitterMethods, {
    on: emitterMethods.addListener,
    off: emitterMethods.removeListener,
  });
  Object.assign(EventEmitter, {
    EventEmitter,
    usingDomains: false,
    captureRejectionSymbol: Symbol.for('nodejs.rejection'),
    errorMonitor,
  });
  Object.defineProperties(EventEmitter, {
    defaultMaxListeners: {
      enumerable: true,
      get: () => defaultMaxListeners,
      set(count) {
        checkMaxListeners(count, 'defaultMaxListeners');
        defaultMaxListeners = count;
      },
    },
    captureRejections: {
      enumerable: true,
      get: () => false,
      set(enabled) {
        if (enabled) {
          throw codedError(
            Error,
            'ERR_ENGINE_UNAVAILABLE',
            'compact-engine: node:events.captureRejections is not available',
          );
        }
      },
    },
  });

  const timers = {
    setTimeout: globalThis.setTimeout,
    setInterval: globalThis.setInterval,
    setImmediate: globalThis.setImmediate,
    clearTimeout: globalThis.clearTimeout,
    clearInterval: globalThis.clearInterval,
    clearImmediate: globalThis.clearImmediate,
  };

  // Aliases share one object, as in Node: `node:path/posix` is `node:path`, `node:sys`
  // is `node:util`, `node:process` is `process`.
  const shims = {
    events: EventEmitter,
    fs,
    path,
    'path/posix': path,
    url,
    crypto,
    os,
    util,
    sys: util,
    'util/types': util.types,
    buffer: {
      Buffer: internal.Buffer,
      atob: globalThis.atob,
      btoa: globalThis.btoa,
      constants: { MAX_LENGTH: Number.MAX_SAFE_INTEGER },
      kMaxLength: Number.MAX_SAFE_INTEGER,
      INSPECT_MAX_BYTES: 50,
    },
    async_hooks: { AsyncLocalStorage: internal.AsyncLocalStorage },
    tty: { isatty: () => false },
    timers,
    process: internal.process,
    console: globalThis.console,
  };

  // Globals keep their own members: a missing name is inert only as a named import.
  const globalBacked = new Set(['process', 'console']);

  // The members each shim implements, taken before the inert getters are added.
  const implemented = new Map(
    Object.entries(shims).map(([name, shim]) => [
      name,
      new Set(Object.keys(shim)),
    ]),
  );
  const modules = new Map();
  const inertExports = new Map();

  /** The inert stand-in for export `key` of builtin `name`, one per pair. */
  const inertExport = (name, key) => {
    const id = `node:${name}.${key}`;
    if (!inertExports.has(id)) {
      inertExports.set(id, internal.inert(id));
    }
    return inertExports.get(id);
  };

  /**
   * The module object of builtin `name`: what `require` and the default export give.
   * It is the shim itself, so `path.posix === path` holds, with a counting getter for
   * each Node export name the shim lacks. A global-backed shim gets no getters.
   */
  internal.builtin = (name, exportNames) => {
    const shim = Object.hasOwn(shims, name) ? shims[name] : undefined;
    internal.record(shim ? 'shim' : 'inert', `node:${name}`);
    if (!modules.has(name)) {
      const module = shim ?? {};
      for (const key of globalBacked.has(name) ? [] : exportNames) {
        if (!Object.hasOwn(module, key)) {
          Object.defineProperty(module, key, {
            enumerable: true,
            configurable: true,
            get() {
              internal.record('inert', `node:${name}.${key}`);
              return inertExport(name, key);
            },
          });
        }
      }
      modules.set(name, module);
    }
    return modules.get(name);
  };

  /**
   * Export `key` of builtin `name`, read without counting as a use. `process.exitCode`
   * is an inert accessor, so its named export is `undefined`, as in Node, unread.
   */
  internal.builtinExport = (name, key) => {
    if (name === 'process' && key === 'exitCode') {
      return undefined;
    }
    return implemented.get(name)?.has(key)
      ? shims[name][key]
      : inertExport(name, key);
  };
})(globalThis.Deno.core, globalThis[Symbol.for('compact-engine.internal')]);
