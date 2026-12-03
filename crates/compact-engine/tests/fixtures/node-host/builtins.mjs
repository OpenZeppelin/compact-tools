// Builtin module rows: one JSON line per behaviour, compared with Node's output in
// builtins.out. Paths are printed relative to this file's directory.

import { AsyncLocalStorage } from 'node:async_hooks';
import {
  Buffer as BufferExport,
  atob as bufferAtob,
  btoa as bufferBtoa,
  constants,
  INSPECT_MAX_BYTES,
  kMaxLength,
} from 'node:buffer';
import nodeConsole, { log as consoleLog } from 'node:console';
import * as nodeCrypto from 'node:crypto';
import events, {
  defaultMaxListeners,
  EventEmitter,
  errorMonitor,
} from 'node:events';
import fs, { readFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import posix, { join as posixJoin } from 'node:path/posix';
import nodeProcess, { cwd, env, nextTick } from 'node:process';
import sys from 'node:sys';
import timers, { setImmediate as timersSetImmediate } from 'node:timers';
import { isatty } from 'node:tty';
import { fileURLToPath, pathToFileURL, URL as UrlExport } from 'node:url';
import util from 'node:util';
import types, { isUint8Array } from 'node:util/types';
import bareFs from 'fs';
import required from './requires-builtins.cjs';

const row = (name, value) =>
  console.log(
    JSON.stringify({ row: name, value }, (_, item) =>
      typeof item === 'bigint' ? `${item}n` : item,
    ),
  );

/** `[name, code]` of what `run` throws, or `'no error'`. */
const thrown = (run) => {
  try {
    run();
    return 'no error';
  } catch (error) {
    return [error.name, error.code];
  }
};

const here = import.meta.dirname;
const files = path.join(here, 'files');
const relative = (target) => path.relative(here, target);

// Module identity.
row('modules.sameObject', [
  fs === bareFs,
  required.fs === fs,
  required.prefixedFs === fs,
  required.path === path,
  readFileSync === fs.readFileSync,
  BufferExport === Buffer,
  UrlExport === URL,
]);

// fs.
row('fs.readFileSyncBuffer', [
  Buffer.isBuffer(fs.readFileSync(path.join(files, 'text.txt'))),
  Array.from(fs.readFileSync(path.join(files, 'text.txt'))),
]);
row('fs.readFileSyncText', [
  fs.readFileSync(path.join(files, 'text.txt'), 'utf8'),
  fs.readFileSync(path.join(files, 'text.txt'), { encoding: 'utf-8' }),
  fs.readFileSync(path.join(files, 'text.txt'), 'hex'),
]);
row(
  'fs.readFileSyncUrl',
  fs.readFileSync(pathToFileURL(path.join(files, 'text.txt')), 'utf8'),
);
row(
  'fs.readFileSyncInvalidUtf8',
  fs.readFileSync(path.join(files, 'invalid-utf8.txt'), 'utf8'),
);
row(
  'fs.readFileSyncMissing',
  (() => {
    try {
      fs.readFileSync(path.join(files, 'missing.txt'));
      return 'no error';
    } catch (error) {
      return [error.code, error.errno, error.syscall, relative(error.path)];
    }
  })(),
);
row('fs.readFileSyncDirectory', thrown(() => fs.readFileSync(files))[1]);
row('fs.existsSync', [
  fs.existsSync(path.join(files, 'text.txt')),
  fs.existsSync(path.join(files, 'missing.txt')),
  fs.existsSync(files),
  fs.existsSync(pathToFileURL(files)),
]);
row('fs.readdirSync', fs.readdirSync(files).sort());
row(
  'fs.readdirSyncWithFileTypes',
  fs
    .readdirSync(files, { withFileTypes: true })
    .map((entry) => [
      entry.name,
      entry.isFile(),
      entry.isDirectory(),
      entry.isSymbolicLink(),
    ])
    .sort(),
);
{
  const stat = fs.statSync(path.join(files, 'link.txt'));
  const lstat = fs.lstatSync(path.join(files, 'link.txt'));
  row('fs.statSync', [
    stat.isFile(),
    stat.isDirectory(),
    stat.isSymbolicLink(),
    stat.size,
    typeof stat.mtimeMs,
  ]);
  row('fs.lstatSync', [lstat.isFile(), lstat.isSymbolicLink()]);
  row('fs.statSyncDirectory', fs.statSync(files).isDirectory());
}
row('fs.statSyncNoEntry', [
  fs.statSync(path.join(files, 'missing.txt'), { throwIfNoEntry: false }),
  thrown(() => fs.statSync(path.join(files, 'missing.txt')))[1],
]);
row('fs.realpathSync', relative(fs.realpathSync(path.join(files, 'link.txt'))));

// path.
row('path.constants', [path.sep, path.delimiter, path.posix === path]);
row('path.join', [
  path.join('a', 'b', '../c', './d'),
  path.join('/a/', '/b/'),
  path.join(''),
  path.join('a', ''),
  path.join('..', 'a'),
]);
row('path.resolveAbsolute', [
  path.resolve('/a', '/b'),
  path.resolve('/a', 'b', '../c'),
  path.resolve('/a/b/'),
]);
row('path.resolveRelative', [
  path.resolve('x') === path.join(process.cwd(), 'x'),
  path.resolve() === process.cwd(),
]);
row('path.normalize', [
  path.normalize('/a//b/../c/.'),
  path.normalize('a/../../b'),
  path.normalize('./'),
  path.normalize(''),
  path.normalize('a/b/'),
]);
row('path.dirname', [
  path.dirname('/a/b/c'),
  path.dirname('/a/b/'),
  path.dirname('a'),
  path.dirname('/'),
  path.dirname('/a'),
  path.dirname('a//b'),
]);
row('path.basename', [
  path.basename('/a/b.txt'),
  path.basename('/a/b.txt', '.txt'),
  path.basename('/a/b/'),
  path.basename('/'),
  path.basename('b.txt', 'b.txt'),
  path.basename('a.txt', 'txt'),
]);
row('path.extname', [
  path.extname('a.txt'),
  path.extname('a.b.c'),
  path.extname('.bashrc'),
  path.extname('a.'),
  path.extname('..'),
  path.extname('a/'),
]);
row('path.relative', [
  path.relative('/a/b/c', '/a/d'),
  path.relative('/a', '/a/b/c'),
  path.relative('/a/b', '/a/b'),
]);
row('path.isAbsolute', [path.isAbsolute('/a'), path.isAbsolute('a')]);
row('path.parse', [
  path.parse('/home/u/file.txt'),
  path.parse('file'),
  path.parse('/'),
]);
row('path.format', [
  path.format({ dir: '/a', base: 'b.txt' }),
  path.format({ root: '/', name: 'b', ext: 'txt' }),
  path.format({ root: '/', dir: '/', base: 'f' }),
]);
row(
  'path.notAString',
  thrown(() => path.join('a', 1)),
);

// url.
row('url.fileURLToPath', [
  fileURLToPath('file:///tmp/a%20b.txt'),
  fileURLToPath(new URL('file://localhost/etc/x')),
]);
row('url.fileURLToPathErrors', [
  thrown(() => fileURLToPath('http://a.test/x'))[1],
  thrown(() => fileURLToPath('file://host.test/x'))[1],
  thrown(() => fileURLToPath('file:///a%2Fb'))[1],
]);
row('url.pathToFileURL', [
  pathToFileURL('/tmp/a b#c?d%e').href,
  pathToFileURL('/tmp/dir/').href,
  pathToFileURL('rel') instanceof URL,
]);

// crypto.
{
  const bytes = nodeCrypto.randomBytes(16);
  row('crypto.randomBytes', [Buffer.isBuffer(bytes), bytes.length]);
  row('crypto.webcrypto', nodeCrypto.webcrypto === globalThis.crypto);
  const array = new Uint8Array(4);
  row('crypto.getRandomValues', nodeCrypto.getRandomValues(array) === array);
  row('crypto.randomUUID', nodeCrypto.randomUUID().length);
}
await new Promise((resolve) => {
  nodeCrypto.randomBytes(8, (error, bytes) => {
    row('crypto.randomBytesCallback', [error, bytes.length]);
    resolve();
  });
});

// os, util, buffer, tty.
row('os', [os.EOL, os.platform() === process.platform]);
row('util.inspect', [
  util.inspect({ a: [1, 2], b: 'c' }),
  util.inspect.custom === Symbol.for('nodejs.util.inspect.custom'),
]);
{
  function Parent() {}
  Parent.prototype.hello = () => 'hello';
  function Child() {}
  util.inherits(Child, Parent);
  row('util.inherits', [new Child().hello(), Child.super_ === Parent]);
}
row(
  'util.promisify',
  await util.promisify((value, callback) => callback(null, value * 2))(21),
);
row(
  'util.promisifyRejects',
  await util
    .promisify((callback) => callback(new Error('nope')))()
    .catch((error) => error.message),
);
row('util.deprecate', util.deprecate(() => 1, 'old')());
row('util.debuglog', typeof util.debuglog('x'));
row('util.format', util.format('%s=%d %j', 'a', 42, { b: 1 }));
row('util.textCodecs', [
  util.TextEncoder === TextEncoder,
  util.TextDecoder === TextDecoder,
]);
row('util.types.isUint8Array', [
  util.types.isUint8Array(new Uint8Array(1)),
  util.types.isUint8Array(Buffer.alloc(1)),
  util.types.isUint8Array([]),
]);
row('buffer.maxLength', constants.MAX_LENGTH);
row('buffer.sharedExports', [
  bufferAtob === atob,
  bufferBtoa === btoa,
  bufferAtob('aGk='),
  bufferBtoa('hi'),
  kMaxLength,
  INSPECT_MAX_BYTES,
]);
row('tty.isatty', isatty(1));

// AsyncLocalStorage across every queue.
{
  const storage = new AsyncLocalStorage();
  const seen = [];
  const note = (label) => seen.push(`${label}:${storage.getStore()}`);
  await storage.run('outer', async () => {
    note('sync');
    await null;
    note('await');
    await Promise.resolve().then(() => note('promise'));
    await new Promise((resolve) =>
      setTimeout(() => {
        note('timeout');
        resolve();
      }, 1),
    );
    await new Promise((resolve) =>
      setImmediate(() => {
        note('immediate');
        resolve();
      }),
    );
    await new Promise((resolve) =>
      process.nextTick(() => {
        note('nextTick');
        resolve();
      }),
    );
    await new Promise((resolve) => {
      const interval = setInterval(() => {
        clearInterval(interval);
        note('interval');
        resolve();
      }, 1);
    });
    storage.run('inner', () => note('nested'));
    note('restored');
    storage.exit(() => note('exit'));
  });
  note('after');
  row('asyncLocalStorage', seen);
}
{
  const storage = new AsyncLocalStorage();
  const bound = storage.run('bound', () =>
    AsyncLocalStorage.bind(() => storage.getStore()),
  );
  const snapshot = storage.run('snap', () => AsyncLocalStorage.snapshot());
  storage.enterWith('entered');
  const entered = storage.getStore();
  storage.disable();
  row('asyncLocalStorage.helpers', [
    bound(),
    snapshot(() => storage.getStore()),
    entered,
    storage.getStore(),
  ]);
}

// events.
const thrownMessage = (run) => {
  try {
    run();
    return 'no error';
  } catch (error) {
    return [error.name, error.code, error.message];
  }
};
row('events.module', [
  typeof events,
  events === EventEmitter,
  required.events === EventEmitter,
  EventEmitter.EventEmitter === EventEmitter,
  EventEmitter.name,
  defaultMaxListeners,
  EventEmitter.defaultMaxListeners,
  String(errorMonitor),
  EventEmitter.errorMonitor === errorMonitor,
  EventEmitter.captureRejectionSymbol === Symbol.for('nodejs.rejection'),
  EventEmitter.captureRejections,
  EventEmitter.usingDomains,
  EventEmitter.prototype.on === EventEmitter.prototype.addListener,
  EventEmitter.prototype.off === EventEmitter.prototype.removeListener,
]);
{
  class Socket extends EventEmitter {
    constructor() {
      super();
      this.label = 'socket';
    }
  }
  function Legacy() {
    EventEmitter.call(this);
  }
  util.inherits(Legacy, EventEmitter);
  const socket = new Socket();
  const legacy = new Legacy();
  const bare = Object.create(EventEmitter.prototype);
  const seen = [];
  socket.on('data', function (a, b) {
    seen.push(['socket', this === socket, this.label, a, b]);
  });
  legacy.on('data', (a) => seen.push(['legacy', a]));
  bare.on('data', (a) => seen.push(['bare', a]));
  row('events.subclasses', [
    socket instanceof EventEmitter,
    legacy instanceof EventEmitter,
    socket.emit('data', 1, 2),
    legacy.emit('data', 3),
    bare.emit('data', 4),
    bare.emit('none'),
    seen,
  ]);
}
{
  const emitter = new EventEmitter();
  const order = [];
  const first = () => order.push('first');
  emitter.on('x', first);
  emitter.prependListener('x', () => order.push('prepended'));
  emitter.once('x', () => order.push('once'));
  emitter.prependOnceListener('x', () => order.push('prepended once'));
  emitter.on('x', () => {
    order.push('removes first');
    emitter.off('x', first);
    emitter.on('x', () => order.push('added during emit'));
  });
  emitter.emit('x');
  order.push('|');
  emitter.emit('x');
  row('events.order', order);
}
{
  const emitter = new EventEmitter();
  const listener = () => {};
  emitter.on('x', listener);
  emitter.once('x', listener);
  emitter.on('x', listener);
  const raw = emitter.rawListeners('x');
  row('events.listeners', [
    emitter.listenerCount('x'),
    emitter.listenerCount('x', listener),
    emitter.listenerCount('missing'),
    emitter.listeners('x').map((entry) => entry === listener),
    raw.map((entry) => entry === listener),
    raw[1].listener === listener,
  ]);
  emitter.removeListener('x', listener);
  row(
    'events.removeListenerTakesTheLast',
    emitter.rawListeners('x').map((entry) => entry === listener),
  );
  raw[1]();
  raw[1]();
  row('events.onceWrapperCalledDirectly', emitter.listenerCount('x'));
}
{
  const emitter = new EventEmitter();
  const log = [];
  emitter.on('newListener', (name, listener) =>
    log.push(['new', String(name), listener.name]),
  );
  emitter.on('removeListener', (name, listener) =>
    log.push(['removed', String(name), listener.name]),
  );
  function a() {}
  function b() {}
  const symbol = Symbol('s');
  emitter.on('a', a);
  emitter.once(symbol, b);
  emitter.on(1, a);
  emitter.on('0', b);
  log.push(emitter.eventNames().map(String));
  emitter.emit(symbol);
  emitter.removeAllListeners('a');
  log.push(emitter.eventNames().map(String));
  emitter.removeAllListeners();
  log.push(emitter.eventNames().map(String));
  row('events.newAndRemoveListener', log);
}
{
  const emitter = new EventEmitter();
  const boom = new Error('boom');
  const emitError = (value) => {
    try {
      emitter.emit('error', value);
      return 'no error';
    } catch (error) {
      return error === value
        ? 'the value itself'
        : [error.name, error.code, error.message, error.context === value];
    }
  };
  row('events.unhandledError', [
    emitError(boom),
    emitError('text'),
    emitError(42),
    emitError(undefined),
    emitError({ a: 1 }),
  ]);
  const monitored = [];
  emitter.on(errorMonitor, (error) => monitored.push(error.message));
  row('events.errorMonitor', [emitError(boom), monitored]);
  emitter.on('error', (error) => monitored.push(`handled ${error.message}`));
  row('events.handledError', [emitter.emit('error', boom), monitored]);
}
row('events.badArguments', [
  thrownMessage(() => new EventEmitter().on('x', 1)),
  thrownMessage(() => new EventEmitter().setMaxListeners(-1)),
  thrownMessage(() => new EventEmitter().setMaxListeners('a')),
  thrownMessage(() => {
    EventEmitter.defaultMaxListeners = -1;
  }),
]);
row('events.maxListeners', [
  new EventEmitter().getMaxListeners(),
  new EventEmitter().setMaxListeners(3).getMaxListeners(),
  new EventEmitter().setMaxListeners(0).getMaxListeners(),
]);

// What a sloppy-mode callback sees as its caller: null when the caller is strict.
{
  const callers = [];
  const sloppy = new Function(
    'push',
    'label',
    'return function probe() { push([label, probe.caller === null ? null : typeof probe.caller]); };',
  );
  const probe = (label) => sloppy((item) => callers.push(item), label);
  const storage = new AsyncLocalStorage();
  storage.run('s', probe('asyncLocalStorage.run'));
  AsyncLocalStorage.bind(probe('asyncLocalStorage.bind'))();
  AsyncLocalStorage.snapshot()(probe('asyncLocalStorage.snapshot'));
  const emitter = new EventEmitter();
  emitter.on('e', probe('events.emit'));
  emitter.once('e', probe('events.once'));
  emitter.emit('e');
  await new Promise((resolve) => {
    setTimeout(probe('setTimeout'), 0);
    setImmediate(probe('setImmediate'));
    process.nextTick(probe('nextTick'));
    setTimeout(resolve, 5);
  });
  row('strict.callers', callers.sort());
}

// Builtins whose object is a global or another builtin's.
row('aliases.identity', [
  nodeProcess === process,
  env === process.env,
  cwd === process.cwd,
  nextTick === process.nextTick,
  nodeConsole === console,
  consoleLog === console.log,
  timers.setTimeout === setTimeout,
  timers.clearInterval === clearInterval,
  timersSetImmediate === setImmediate,
  posix === path,
  posixJoin === path.join,
  types === util.types,
  isUint8Array === util.types.isUint8Array,
  sys === util,
]);
row('aliases.calls', [
  cwd() === process.cwd(),
  posixJoin('a', 'b'),
  isUint8Array(Buffer.alloc(1)),
  sys.format('%s!', 'x'),
  await new Promise((resolve) => timersSetImmediate(resolve, 'immediate')),
]);

// fs options and inputs past the basic reads.
row(
  'fs.readdirSyncRecursive',
  fs.readdirSync(files, { recursive: true }).sort(),
);
row(
  'fs.readdirSyncRecursiveDirents',
  fs
    .readdirSync(files, { recursive: true, withFileTypes: true })
    .map((entry) => [
      entry.name,
      relative(entry.parentPath),
      entry.isFile(),
      entry.isDirectory(),
    ])
    .sort(),
);
row(
  'fs.direntParentPath',
  fs
    .readdirSync(files, { withFileTypes: true })
    .map((entry) => [
      entry.name,
      relative(entry.parentPath),
      Object.keys(entry),
    ])
    .sort(),
);
{
  const failure = (run) => {
    try {
      run();
      return 'no error';
    } catch (error) {
      return [
        error.code,
        error.message,
        error.errno,
        error.syscall,
        error.path,
      ];
    }
  };
  row('fs.emptyPath', [
    fs.existsSync(''),
    failure(() => fs.readFileSync('')),
    failure(() => fs.readFileSync('', 'utf8')),
    failure(() => fs.statSync('')),
    failure(() => fs.lstatSync('')),
    failure(() => fs.readdirSync('')),
    fs.statSync('', { throwIfNoEntry: false }),
    fs.realpathSync('') === process.cwd(),
  ]);
}
{
  const stat = fs.statSync(files);
  row('fs.statSyncMtime', [
    stat.mtime instanceof Date,
    stat.mtime.getTime() === Math.round(stat.mtimeMs),
  ]);
}

// path edge cases: suffixes equal to or longer than the segment, leading `//`, dots.
row('path.basenameEdges', [
  path.basename('/a/.hidden', '.hidden'),
  path.basename('/a/b.txt', 'b.txt'),
  path.basename('/a/b.txt/', 'b.txt'),
  path.basename('/a/b.txt//', 'txt'),
  path.basename('a/', '.a'),
  path.basename('/a/', 'ba'),
  path.basename('./', '..'),
  path.basename('aaa', 'aaa'),
  path.basename('aaa', 'aaaa'),
  path.basename('//', 'x'),
  path.basename('/', '/'),
  path.basename('a.js.js', '.js'),
  path.basename('a', 'xa'),
  path.basename('x.js', ''),
]);
row('path.dirnameEdges', [
  path.dirname('//x'),
  path.dirname('//'),
  path.dirname('///'),
  path.dirname('//x/y'),
  path.dirname('///x'),
  path.dirname('/x//'),
  path.dirname('x//y//'),
  path.dirname('//a//b'),
  path.dirname('//x/'),
]);
row('path.parseEdges', [
  path.parse('/..'),
  path.parse('/../'),
  path.parse('//..'),
  path.parse('/a/..'),
  path.parse('..'),
  path.parse('...'),
  path.parse('/..a'),
  path.parse('//a'),
  path.parse('a//b.c//'),
  path.extname('/..'),
]);

// Values Node coerces or defaults where a shim used to pass them through.
{
  const env = process.env;
  env.ROW_NUMBER = 5;
  env.ROW_UNDEFINED = undefined;
  env.ROW_OBJECT = {};
  Object.defineProperty(env, 'ROW_DEFINED', {
    value: 7,
    writable: true,
    enumerable: true,
    configurable: true,
  });
  row('process.envCoercion', [
    typeof env.ROW_NUMBER,
    env.ROW_NUMBER,
    env.ROW_UNDEFINED,
    env.ROW_OBJECT,
    typeof env.ROW_DEFINED,
    thrown(() => {
      env.ROW_SYMBOL = Symbol('s');
    }),
    delete env.ROW_NUMBER,
    'ROW_NUMBER' in env,
  ]);
  for (const name of ['ROW_UNDEFINED', 'ROW_OBJECT', 'ROW_DEFINED']) {
    delete env[name];
  }
}
row('util.formatFloat', [
  util.format('%f', '1.5'),
  util.format('%f', 2),
  util.format('%f', 'x'),
  util.format('%f', 5n),
  util.format('%f', Symbol('s')),
  util.format('%f'),
  util.format('%f %s', '1e3', 'a'),
]);
{
  const storage = new AsyncLocalStorage({ defaultValue: 'd', name: 'n' });
  const seen = [storage.getStore(), storage.name];
  storage.run('r', () => seen.push(storage.getStore()));
  storage.run(undefined, () => seen.push(storage.getStore()));
  storage.exit(() => seen.push(storage.getStore()));
  seen.push(storage.getStore());
  storage.enterWith('e');
  seen.push(storage.getStore());
  storage.disable();
  seen.push(storage.getStore());
  const plain = new AsyncLocalStorage();
  seen.push(plain.getStore(), plain.name);
  row('asyncLocalStorage.defaultValue', [
    seen,
    thrown(() => new AsyncLocalStorage(5)),
  ]);
}
