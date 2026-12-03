// Builtin module rows: one JSON line per behaviour, compared with Node's output in
// builtins.out. Paths are printed relative to this file's directory.

import { AsyncLocalStorage } from 'node:async_hooks';
import { Buffer as BufferExport, constants } from 'node:buffer';
import * as nodeCrypto from 'node:crypto';
import fs, { readFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { isatty } from 'node:tty';
import { fileURLToPath, pathToFileURL, URL as UrlExport } from 'node:url';
import util from 'node:util';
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
