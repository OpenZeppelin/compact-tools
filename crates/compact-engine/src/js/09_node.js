// The node:* shims and the module objects the builtin facades and `require` return. A
// shim has only the members the host table lists; every other Node export name of the
// module is an inert stand-in that throws when called.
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

  const dirname = (text) => {
    checkString(text, 'path');
    if (text === '') {
      return '.';
    }
    const trimmed = trimTrailingSlashes(text);
    if (trimmed === '') {
      return '/';
    }
    const slash = trimmed.lastIndexOf('/');
    if (slash === -1) {
      return '.';
    }
    return slash === 0 ? '/' : trimmed.slice(0, slash);
  };

  const basename = (text, suffix) => {
    checkString(text, 'path');
    if (suffix !== undefined) {
      checkString(suffix, 'suffix');
    }
    const trimmed = trimTrailingSlashes(text);
    const base = trimmed.slice(trimmed.lastIndexOf('/') + 1);
    if (suffix && base.endsWith(suffix)) {
      return base.slice(0, base.length - suffix.length);
    }
    return base;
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
    const ext = extname(text);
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

  /** Runs a file op on `given`, decorating its errno error as Node does. */
  const fsCall = (syscall, given, run) => {
    const full = absolute(given);
    try {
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

    constructor(name, kind) {
      this.name = name;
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
        return ops.op_engine_fs_exists(absolute(toPath(file)));
      } catch {
        return false;
      }
    },
    readdirSync(file, options) {
      const entries = fsCall('scandir', toPath(file), (full) =>
        ops.op_engine_fs_readdir(full),
      );
      return options?.withFileTypes
        ? entries.map(({ name, kind }) => new Dirent(name, kind))
        : entries.map(({ name }) => name);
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

  const shims = {
    fs,
    path,
    url,
    crypto,
    os,
    util,
    buffer: {
      Buffer: internal.Buffer,
      constants: { MAX_LENGTH: Number.MAX_SAFE_INTEGER },
    },
    async_hooks: { AsyncLocalStorage: internal.AsyncLocalStorage },
    tty: { isatty: () => false },
  };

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
   * each Node export name the shim lacks.
   */
  internal.builtin = (name, exportNames) => {
    const shim = Object.hasOwn(shims, name) ? shims[name] : undefined;
    internal.record(shim ? 'shim' : 'inert', `node:${name}`);
    if (!modules.has(name)) {
      const module = shim ?? {};
      for (const key of exportNames) {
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

  /** Export `key` of builtin `name`, read without counting as a use. */
  internal.builtinExport = (name, key) =>
    implemented.get(name)?.has(key) ? shims[name][key] : inertExport(name, key);
})(globalThis.Deno.core, globalThis[Symbol.for('compact-engine.internal')]);
