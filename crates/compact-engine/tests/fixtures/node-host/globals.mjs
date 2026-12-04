// Global rows: one JSON line per behaviour, compared with Node's output in globals.out.
// No paths, no clocks, no entropy in the output.

const row = (name, value) =>
  console.log(
    JSON.stringify({ row: name, value }, (_, item) =>
      typeof item === 'bigint' ? `${item}n` : item,
    ),
  );

/** `[name, code, message]` of what `run` throws, or `'no error'`. */
const thrown = (run) => {
  try {
    run();
    return 'no error';
  } catch (error) {
    return [error.name, error.code, error.message];
  }
};

const bytes = (view) => Array.from(view);

/** `value`'s class tag, and the descriptor its prototype holds the tag in. */
const classTag = (value) => [
  Object.prototype.toString.call(value),
  Object.getOwnPropertyDescriptor(
    Object.getPrototypeOf(value),
    Symbol.toStringTag,
  ),
];

// Engine built-ins and aliases.
row('global.isGlobalThis', global === globalThis);
row('global.removed', [
  typeof Deno,
  typeof globalThis.__bootstrap,
  typeof Temporal,
]);
row('engine.types', [
  typeof WebAssembly,
  typeof FinalizationRegistry,
  typeof WeakRef,
  typeof Intl,
  typeof queueMicrotask,
  typeof 1n,
]);
row('engine.bigint', (2n ** 70n + 5n) % 1_000_007n);
row('engine.symbolDispose', [
  typeof Symbol.dispose,
  typeof Symbol.asyncDispose,
]);
{
  const log = [];
  {
    using _resource = { [Symbol.dispose]: () => log.push('disposed') };
    log.push('inside');
  }
  row('engine.using', log);
}
row('engine.captureStackTrace', [
  typeof Error.captureStackTrace,
  Error.stackTraceLimit,
]);
row('engine.intl', [
  new Intl.NumberFormat('en-US').format(1234567.891),
  new Date(0).toLocaleString('en-US', { timeZone: 'UTC' }),
  'é'.normalize('NFD').length,
  'a'.localeCompare('b', 'en-US'),
]);

// TextEncoder and TextDecoder.
const encoder = new TextEncoder();
row('textEncoder.encoding', encoder.encoding);
row('textEncoder.encode', bytes(encoder.encode('hé€😀')));
{
  const target = new Uint8Array(5);
  row('textEncoder.encodeInto', [
    encoder.encodeInto('a€😀', target),
    bytes(target),
  ]);
}
row('textDecoder.decode', new TextDecoder().decode(encoder.encode('hé€😀')));
row(
  'textDecoder.properties',
  (() => {
    const decoder = new TextDecoder('UTF8', { fatal: true });
    return [decoder.encoding, decoder.fatal, decoder.ignoreBOM];
  })(),
);
row(
  'textDecoder.stripsBom',
  new TextDecoder().decode(new Uint8Array([0xef, 0xbb, 0xbf, 0x41])).length,
);
row(
  'textDecoder.ignoreBOM',
  new TextDecoder('utf-8', { ignoreBOM: true }).decode(
    new Uint8Array([0xef, 0xbb, 0xbf, 0x41]),
  ).length,
);
row(
  'textDecoder.lossy',
  new TextDecoder().decode(new Uint8Array([0x61, 0xff, 0x62])),
);
row(
  'textDecoder.fatal',
  thrown(() =>
    new TextDecoder('utf-8', { fatal: true }).decode(new Uint8Array([0xff])),
  ),
);
row(
  'textDecoder.arrayBuffer',
  new TextDecoder().decode(new Uint8Array([0x68, 0x69]).buffer),
);
row(
  'textDecoder.unknownLabel',
  thrown(() => new TextDecoder('nope')),
);
row('textEncoder.tag', classTag(new TextEncoder()));
row('textDecoder.tag', classTag(new TextDecoder()));

// atob, btoa and DOMException.
row('btoa', [btoa('hello'), btoa(''), btoa('ÿþ')]);
row('atob', [atob('aGVsbG8='), atob('aGVsbG8'), atob(' aGVs bG8= ')]);
row(
  'atob.invalid',
  thrown(() => atob('a')),
);
row(
  'btoa.invalid',
  thrown(() => btoa('Ā')),
);
{
  const error = new DOMException('full', 'QuotaExceededError');
  row('domException', [
    error.name,
    error.message,
    error.code,
    error instanceof Error,
    new DOMException('x').name,
    new DOMException('x', 'NotFoundError').code,
  ]);
}
row('domException.tag', classTag(new DOMException('x')));

// crypto.
row(
  'crypto.getRandomValues',
  (() => {
    const array = new Uint8Array(65_536);
    return crypto.getRandomValues(array) === array;
  })(),
);
row(
  'crypto.quota',
  thrown(() => crypto.getRandomValues(new Uint8Array(65_537))),
);
row(
  'crypto.quotaCode',
  (() => {
    try {
      crypto.getRandomValues(new Uint8Array(65_537));
      return 'no error';
    } catch (error) {
      return [error instanceof DOMException, error.code];
    }
  })(),
);
row(
  'crypto.notIntegers',
  thrown(() => crypto.getRandomValues(new Float64Array(1)))[0],
);
row(
  'crypto.randomUUID',
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(
    crypto.randomUUID(),
  ),
);

// Buffer.
row('buffer.instanceOfUint8Array', Buffer.from('a') instanceof Uint8Array);
row('buffer.fromUtf8', bytes(Buffer.from('hé€')));
row('buffer.fromHex', bytes(Buffer.from('0aFfz1', 'hex')));
row('buffer.fromHexOdd', bytes(Buffer.from('abc', 'hex')));
row('buffer.fromBase64', bytes(Buffer.from('aGVsbG8=', 'base64')));
row('buffer.fromBase64Unpadded', bytes(Buffer.from('aGVsbA', 'base64')));
row('buffer.fromBase64UrlChars', bytes(Buffer.from('-_-_', 'base64')));
row('buffer.fromBase64Url', bytes(Buffer.from('-_-_', 'base64url')));
row('buffer.fromLatin1', bytes(Buffer.from('ÿĀ', 'latin1')));
row('buffer.fromBinary', bytes(Buffer.from('é', 'binary')));
row('buffer.fromAscii', bytes(Buffer.from('aé', 'ascii')));
row('buffer.fromArray', bytes(Buffer.from([1, 256, -1, 3.7])));
row('buffer.fromView', bytes(Buffer.from(new Uint16Array([1, 258]))));
{
  const backing = new Uint8Array([1, 2, 3, 4]).buffer;
  const shared = Buffer.from(backing, 1, 2);
  shared[0] = 9;
  row('buffer.fromArrayBuffer', [
    bytes(shared),
    bytes(new Uint8Array(backing)),
  ]);
}
row('buffer.fromObject', thrown(() => Buffer.from({}))[1]);
row(
  'buffer.unknownEncoding',
  thrown(() => Buffer.from('a', 'nope')),
);
row('buffer.alloc', [
  bytes(Buffer.alloc(3)),
  bytes(Buffer.alloc(4, 'ab')),
  bytes(Buffer.alloc(3, 7)),
]);
row('buffer.allocUnsafe', Buffer.allocUnsafe(5).length);
row('buffer.concat', [
  bytes(Buffer.concat([Buffer.from([1, 2]), new Uint8Array([3])])),
  bytes(Buffer.concat([Buffer.from([1, 2]), Buffer.from([3])], 2)),
]);
row('buffer.isBuffer', [
  Buffer.isBuffer(Buffer.alloc(1)),
  Buffer.isBuffer(new Uint8Array(1)),
]);
row('buffer.byteLength', [
  Buffer.byteLength('hé'),
  Buffer.byteLength('abcd', 'hex'),
  Buffer.byteLength('aGk=', 'base64'),
  Buffer.byteLength(new Uint8Array(3)),
]);
row('buffer.compareStatic', [
  Buffer.compare(Buffer.from([1]), Buffer.from([2])),
  Buffer.compare(Buffer.from([2]), Buffer.from([1, 0])),
]);
{
  const sample = Buffer.from([0x00, 0x7f, 0x80, 0xe9, 0xff]);
  row('buffer.toString', {
    hex: sample.toString('hex'),
    base64: sample.toString('base64'),
    base64url: sample.toString('base64url'),
    latin1: sample.toString('latin1'),
    binary: sample.toString('binary'),
    ascii: sample.toString('ascii'),
    utf8: Buffer.from('hé').toString('utf8'),
    utf8Lossy: sample.toString(),
    range: Buffer.from('hello').toString('utf8', 1, 3),
  });
}
row('buffer.equals', [
  Buffer.from('ab').equals(Buffer.from('ab')),
  Buffer.from('ab').equals(new Uint8Array([97, 99])),
]);
row('buffer.compare', [
  Buffer.from('b').compare(Buffer.from('a')),
  Buffer.from('abc').compare(Buffer.from('xbc'), 1, 3, 1, 3),
]);
{
  const target = Buffer.alloc(4);
  const copied = Buffer.from([1, 2, 3]).copy(target, 2);
  row('buffer.copy', [copied, bytes(target)]);
}
{
  const parent = Buffer.from([1, 2, 3, 4]);
  const sub = parent.subarray(1, 3);
  const sliced = parent.slice(2);
  sub[0] = 20;
  sliced[1] = 40;
  row('buffer.subarraySlice', [
    bytes(parent),
    Buffer.isBuffer(sub),
    Buffer.isBuffer(sliced),
  ]);
}
{
  const target = Buffer.alloc(6);
  row('buffer.write', [
    target.write('hi'),
    target.write('ff', 2, 'hex'),
    target.write('€', 4),
    bytes(target),
  ]);
}
row('buffer.fill', [
  bytes(Buffer.alloc(5).fill('ab', 1)),
  bytes(Buffer.alloc(3).fill(0x1ff)),
  bytes(Buffer.alloc(4).fill('6162', 'hex')),
]);
{
  /** The bytes `run` returns, or what it throws. */
  const result = (run) => {
    try {
      return bytes(run());
    } catch (error) {
      return [error.name, error.code, error.message];
    }
  };
  const four = () => Buffer.alloc(4);
  row('buffer.fillChecks', [
    result(() => four().fill(1, -1)),
    result(() => four().fill(1, 0, 100)),
    result(() => four().fill(1, Number.NaN)),
    result(() => four().fill(1, 1.7)),
    result(() => four().fill('a', 0, 9)),
    result(() => four().fill(1, 2 ** 53)),
    result(() => four().fill(1, undefined, 2)),
    result(() => four().fill('a', 1, 2, 'nope')),
    result(() => four().fill(1, 2, 1)),
    result(() => four().fill(1, 1n)),
  ]);
  row('buffer.constructorChecks', [
    result(() => new Buffer({})),
    result(() => new Buffer(null)),
    result(() => new Buffer()),
    result(() => new Buffer(-1)),
    result(() => new Buffer(2)),
    result(() => new Buffer(2, 'hex')),
    result(() => new Buffer(true)),
    result(() => new Buffer(new ArrayBuffer(4), 5)),
    result(() => new Buffer(new ArrayBuffer(4), 1, 9)),
    result(() => new Buffer(new ArrayBuffer(4), 1, 2)),
  ]);
  const a = Buffer.from('a');
  row('buffer.concatChecks', [
    result(() => Buffer.concat([a], 'x')),
    result(() => Buffer.concat([a], -1)),
    result(() => Buffer.concat([a], 1.5)),
    result(() => Buffer.concat([a], null)),
    result(() => Buffer.concat([a], 3)),
    result(() => Buffer.concat([], 3)),
  ]);
}
row('buffer.toJSON', JSON.stringify(Buffer.from([1, 2])));
{
  const buffer = Buffer.from([1, 2, 3, 4, 5, 6, 7, 8]);
  row('buffer.readUInt', [
    buffer.readUInt8(1),
    buffer.readUInt16LE(0),
    buffer.readUInt16BE(0),
    buffer.readUInt32LE(0),
    buffer.readUInt32BE(4),
    buffer.readBigUInt64LE(0),
    buffer.readBigUInt64BE(0),
  ]);
  row(
    'buffer.readOutOfRange',
    thrown(() => buffer.readUInt32LE(6)),
  );
}
{
  const buffer = Buffer.alloc(8);
  row('buffer.writeUInt', [
    buffer.writeUInt8(255, 0),
    buffer.writeUInt16LE(0x0102, 1),
    buffer.writeUInt16BE(0x0304, 3),
    bytes(buffer),
  ]);
  row('buffer.writeUInt32', [
    buffer.writeUInt32LE(0x01020304, 0),
    buffer.writeUInt32BE(0x05060708, 4),
    bytes(buffer),
  ]);
  row('buffer.writeBigUInt64', [
    buffer.writeBigUInt64LE(0x0102030405060708n),
    bytes(buffer),
    buffer.writeBigUInt64BE(0x0102030405060708n),
    bytes(buffer),
  ]);
  row(
    'buffer.writeOutOfRange',
    thrown(() => buffer.writeUInt8(256)),
  );
}

// URL.
{
  const url = new URL('https://user:pw@example.com:8080/p/a%20b?q=1#h');
  row('url.components', {
    href: url.href,
    protocol: url.protocol,
    username: url.username,
    host: url.host,
    hostname: url.hostname,
    port: url.port,
    pathname: url.pathname,
    search: url.search,
    hash: url.hash,
    origin: url.origin,
  });
  // The password is compared, so its value never reaches the log.
  row('url.passwordIsTheLiteral', url.password === 'pw');
  row('url.serialise', [String(url), JSON.stringify({ url })]);
}
row('url.defaultPort', [
  new URL('https://example.com:443/').port,
  new URL('https://example.com:443/').host,
]);
row('url.emptyQueryAndFragment', [
  new URL('http://a.test/?#').search,
  new URL('http://a.test/?#').hash,
]);
row('url.relative', new URL('../c?x', 'http://a.test/a/b/').href);
row(
  'url.file',
  (() => {
    const url = new URL('file:///tmp/a%20b.txt');
    return [url.pathname, url.origin, url.host];
  })(),
);
row('url.canParse', [
  URL.canParse('http://a.test'),
  URL.canParse('nope'),
  URL.canParse('x', 'http://a.test'),
]);
row('url.invalid', thrown(() => new URL('nope')).slice(0, 2));
row('url.tag', classTag(new URL('http://a.test/')));

// structuredClone and performance.
{
  const source = { a: [1, { b: 2 }], when: new Date(0), big: 3n };
  const clone = structuredClone(source);
  row('structuredClone', [
    clone !== source && clone.a !== source.a,
    clone.a,
    clone.when instanceof Date && clone.when.getTime(),
    clone.big,
  ]);
}
{
  const first = new ArrayBuffer(4);
  const memory = new WebAssembly.Memory({ initial: 1 });
  row('structuredClone.transferChecks', [
    thrown(() => structuredClone(1, { transfer: [first, memory.buffer] })),
    first.detached,
    thrown(() => structuredClone(1, { transfer: [1] })),
  ]);
}
row('performance', [
  typeof performance.now(),
  performance.now() >= 0,
  typeof performance.timeOrigin,
]);

// process.
// The platform and arch values depend on the host: a Rust test checks them.
row('process.identity', [
  typeof process.platform,
  typeof process.arch,
  process.version,
  process.versions.node,
  process.release.name,
]);
row('process.argvLength', process.argv.length);
row('process.types', [
  typeof process.cwd(),
  typeof process.env,
  process.stdout.fd,
  process.stderr.fd,
]);
row('process.stdoutWrite', process.stdout.write('process.stdout.write line\n'));
row('process.hrtime', [
  process.hrtime().length,
  typeof process.hrtime.bigint(),
  process.hrtime(process.hrtime()).length,
]);
row('process.memoryUsage', Object.keys(process.memoryUsage()));
row('process.on', process.on('anything', () => {}) === process);
row(
  'process.envSymbol',
  thrown(() => {
    process.env[Symbol('key')] = 1;
  }),
);

// Task order. Each row settles when its last expected entry arrives, never on a clock,
// so a slow machine cannot cut a row short.

/** Runs `schedule(push)` and resolves with the log once it holds `count` entries. */
const collect = (count, schedule) =>
  new Promise((resolve) => {
    const log = [];
    schedule((entry) => {
      log.push(entry);
      if (log.length === count) {
        resolve(log);
      }
    });
  });

// At top level a 0 ms timeout races the first immediate in Node itself, so the row
// leaves it out; inside a timer callback the order is fixed.
row(
  'tasks.topLevelOrder',
  await collect(4, (push) => {
    setImmediate(() => push('immediate'));
    Promise.resolve().then(() => push('promise'));
    queueMicrotask(() => push('microtask'));
    process.nextTick(() => push('nextTick'));
  }),
);
row(
  'tasks.inTimerOrder',
  await collect(4, (push) => {
    setTimeout(() => {
      Promise.resolve().then(() => push('promise'));
      process.nextTick(() => push('nextTick'));
      setImmediate(() => push('immediate'));
      setTimeout(() => push('timeout'), 0);
    }, 0);
  }),
);
row(
  'tasks.argumentsAndClears',
  (
    await collect(4, (push) => {
      const cancelled = setTimeout(() => push('cancelled timeout'), 0);
      clearTimeout(cancelled);
      const skipped = setImmediate(() => push('cancelled immediate'));
      clearImmediate(skipped);
      setImmediate((a, b) => push(`immediate ${a} ${b}`), 1, 2);
      setTimeout((a) => push(`timeout ${a}`), 1, 'arg');
      process.nextTick((a) => push(`nextTick ${a}`), 'arg');
      let ticks = 0;
      const interval = setInterval(() => {
        ticks += 1;
        if (ticks === 3) {
          clearInterval(interval);
          push(`interval ${ticks}`);
        }
      }, 1);
    })
  ).sort(),
);
row(
  'timers.handleType',
  (() => {
    const handle = setTimeout(() => {}, 0);
    clearTimeout(handle);
    return typeof handle;
  })(),
);
row('timers.notAFunction', thrown(() => setTimeout('code', 0))[1]);
{
  const timeout = setTimeout(() => {}, 1000);
  const immediate = setImmediate(() => {});
  row('timers.handleMethods', [
    ['ref', 'unref', 'hasRef', 'refresh', 'close'].map(
      (name) => typeof timeout[name],
    ),
    ['ref', 'unref', 'hasRef', 'refresh'].map((name) => typeof immediate[name]),
    timeout.constructor.name,
    immediate.constructor.name,
  ]);
  row('timers.timeoutRef', [
    timeout.hasRef(),
    timeout.unref() === timeout,
    timeout.hasRef(),
    timeout.ref() === timeout,
    timeout.hasRef(),
    timeout.refresh() === timeout,
  ]);
  row('timers.immediateRef', [
    immediate.hasRef(),
    immediate.unref() === immediate,
    immediate.hasRef(),
    immediate.ref() === immediate,
    immediate.hasRef(),
  ]);
  const closed = timeout.close() === timeout;
  clearImmediate(immediate);
  row('timers.cleared', [
    closed,
    timeout.hasRef(),
    timeout.refresh() === timeout,
    immediate.hasRef(),
    immediate.ref() === immediate,
    immediate.hasRef(),
  ]);
}
row(
  'timers.this',
  await collect(3, (push) => {
    const timeout = setTimeout(function () {
      push(['timeout', this === timeout, timeout.hasRef()]);
    }, 1);
    const interval = setInterval(function () {
      clearInterval(interval);
      push(['interval', this === interval]);
    }, 1);
    const immediate = setImmediate(function () {
      push(['immediate', this === immediate]);
    });
  }).then((items) => items.sort()),
);
row(
  'timers.refresh',
  await collect(2, (push) => {
    const refreshed = setTimeout(() => push('refreshed'), 200);
    setTimeout(() => refreshed.refresh(), 100);
    setTimeout(() => push('later'), 250);
  }),
);

// Buffer members where Node's differ from Uint8Array's.
{
  const text = Buffer.from('hello world');
  row('buffer.indexOf', [
    text.indexOf('world'),
    text.indexOf(Buffer.from('lo')),
    text.indexOf(new Uint8Array([108, 108])),
    text.indexOf(111),
    text.indexOf(111 + 256),
    text.indexOf('o', 5),
    text.indexOf('o', -4),
    text.indexOf('o', 100),
    text.indexOf('o', 'utf8'),
    text.indexOf('6c6c', 'hex'),
    text.indexOf('6c6c', 0, 'hex'),
    text.indexOf(''),
    text.indexOf('', 4),
    text.indexOf('', 100),
    text.indexOf(Buffer.alloc(0), 3),
    text.indexOf('zz'),
    text.indexOf('world!'),
    text.indexOf('d', 10),
  ]);
  row('buffer.lastIndexOf', [
    text.lastIndexOf('o'),
    text.lastIndexOf('o', 5),
    text.lastIndexOf('o', -5),
    text.lastIndexOf('o', -100),
    text.lastIndexOf(Buffer.from('l')),
    text.lastIndexOf(108),
    text.lastIndexOf('h', 0),
    text.lastIndexOf(''),
    text.lastIndexOf('', 3),
    text.lastIndexOf('zz'),
  ]);
  row('buffer.includes', [
    text.includes('wor'),
    text.includes('wor', 7),
    text.includes(Buffer.from('xyz')),
    text.includes(104),
    text.includes(''),
  ]);
  row('buffer.indexOfBadValue', [
    thrown(() => text.indexOf({})),
    thrown(() => text.indexOf(null)),
    thrown(() => text.includes(true)),
  ]);
  row('buffer.toLocaleString', [
    text.toLocaleString(),
    Buffer.from([0xff]).toLocaleString('hex'),
    Buffer.prototype.toLocaleString === Buffer.prototype.toString,
  ]);
}
row('buffer.constructor', [
  bytes(new Buffer('ab')),
  bytes(new Buffer('6162', 'hex')),
  bytes(new Buffer([1, 2])),
  bytes(new Buffer(3)),
  Buffer.isBuffer(new Buffer('ab')),
]);
row('buffer.argumentChecks', [
  thrown(() => Buffer.concat(['ab'])),
  thrown(() => Buffer.concat('ab')),
  thrown(() => Buffer.from('ab').equals('x')),
  thrown(() => Buffer.from('ab').compare('x')),
  thrown(() => Buffer.compare('a', Buffer.from('a'))),
  thrown(() => Buffer.byteLength(5)),
  thrown(() => Buffer.byteLength({})),
  thrown(() => Buffer.alloc(2).write(12)),
  thrown(() => Buffer.alloc('3')),
  thrown(() => Buffer.alloc(-1)),
  Buffer.alloc(1.5).length,
  thrown(() => Buffer.allocUnsafe('3')),
  thrown(() => Buffer.alloc(2).copy('x')),
]);
row('buffer.fillValues', [
  thrown(() => Buffer.alloc(2).fill('zz', 'hex')),
  thrown(() => Buffer.alloc(2).fill('a', 'hex')),
  bytes(Buffer.alloc(2).fill('abz', 'hex')),
  bytes(Buffer.alloc(2).fill(true)),
  bytes(Buffer.alloc(2).fill(false)),
  bytes(Buffer.alloc(2).fill(-1)),
  bytes(Buffer.alloc(2).fill(1.7)),
  bytes(Buffer.alloc(2).fill(257)),
  bytes(Buffer.alloc(2, 9).fill(null)),
  bytes(Buffer.alloc(2, 9).fill({})),
  bytes(Buffer.alloc(2, 9).fill('7')),
  thrown(() => Buffer.alloc(2).fill(1n)),
  bytes(Buffer.alloc(3).fill('')),
  thrown(() => Buffer.alloc(3).fill(Buffer.alloc(0))),
  thrown(() => Buffer.alloc(3).fill(1, 'utf8')),
]);

// TextDecoder streaming: every split point of a 2, 3 and 4 byte character, a BOM and
// invalid bytes, each chunk's code points listed.
{
  const points = (text) =>
    Array.from(text, (char) => char.codePointAt(0).toString(16));
  const chunks = (decoder, parts) => [
    ...parts.map((part) => points(decoder.decode(part, { stream: true }))),
    points(decoder.decode()),
  ];
  const source = Uint8Array.from([
    0x61, 0xc3, 0xa9, 0xe2, 0x82, 0xac, 0xf0, 0x9f, 0x98, 0x80, 0x62,
  ]);
  const fresh = (parts) => chunks(new TextDecoder(), parts);
  const of = (...items) => Uint8Array.of(...items);
  const splits = [];
  for (let cut = 0; cut <= source.length; cut += 1) {
    splits.push(fresh([source.subarray(0, cut), source.subarray(cut)]));
  }
  row('textDecoder.streamSplits', splits);
  row('textDecoder.streamBytes', [
    fresh(Array.from(source, (byte) => of(byte))),
    fresh([of(0xef, 0xbb), of(0xbf, 0x61)]),
    chunks(new TextDecoder('utf-8', { ignoreBOM: true }), [
      of(0xef),
      of(0xbb, 0xbf, 0x61),
    ]),
    fresh([of(0x61, 0xef, 0xbb, 0xbf, 0x62)]),
    fresh([of(0xe2, 0x82), of(0x61)]),
    fresh([of(0xe2, 0x28), of(0xa1)]),
    fresh([of(0xf0, 0x9f), new Uint8Array(0)]),
    fresh([of(0xed, 0xa0), of(0x80)]),
    fresh([of(0xf4, 0x90), of(0x80, 0x80)]),
  ]);
  row('textDecoder.streamTwoBoms', [
    fresh([of(0xef, 0xbb, 0xbf), of(0xef, 0xbb, 0xbf, 0x61)]),
    fresh([of(0xef, 0xbb, 0xbf, 0xef, 0xbb, 0xbf)]),
  ]);
  const decoder = new TextDecoder();
  row('textDecoder.streamFlush', [
    points(decoder.decode(Uint8Array.of(0xf0, 0x9f, 0x98), { stream: true })),
    points(decoder.decode()),
    points(decoder.decode(Uint8Array.of(0xef, 0xbb, 0xbf, 0x63))),
    points(decoder.decode(Uint8Array.of(0xc3), { stream: true })),
    points(decoder.decode(Uint8Array.of(0x64))),
  ]);
  const fatal = new TextDecoder('utf-8', { fatal: true });
  row('textDecoder.streamFatal', [
    points(fatal.decode(Uint8Array.of(0xc3), { stream: true })),
    thrown(() => fatal.decode()),
    points(fatal.decode(Uint8Array.of(0x65))),
    points(fatal.decode(Uint8Array.of(0xe2, 0x82), { stream: true })),
    points(fatal.decode(Uint8Array.of(0xac), { stream: true })),
    thrown(() => fatal.decode(Uint8Array.of(0xc3, 0x28), { stream: true })),
  ]);
}

// structuredClone: errors as DOMException DataCloneError, and the transfer option.
{
  const cloneError = (run) => {
    try {
      run();
      return 'no error';
    } catch (error) {
      return [
        error.name,
        error.code,
        error.message,
        error instanceof DOMException,
      ];
    }
  };
  row('structuredClone.errors', [
    cloneError(() => structuredClone()),
    structuredClone(undefined) === undefined,
    cloneError(() => structuredClone(() => {})),
    cloneError(() => structuredClone(function named() {})),
    cloneError(() => structuredClone(Symbol('s'))),
    cloneError(() => structuredClone({ a: Symbol('s') })),
    cloneError(() => structuredClone(new WeakMap())),
    cloneError(() => structuredClone({ f() {} })),
  ]);
  const buffer = new Uint8Array([1, 2, 3]).buffer;
  const clone = structuredClone(buffer, { transfer: [buffer] });
  const viewed = new Uint8Array([4, 5]).buffer;
  const view = new Uint8Array(viewed);
  const viewClone = structuredClone({ view }, { transfer: new Set([viewed]) });
  row('structuredClone.transfer', [
    [buffer.byteLength, buffer.detached, bytes(new Uint8Array(clone))],
    [viewed.byteLength, view.length, bytes(viewClone.view)],
  ]);
  const duplicate = new ArrayBuffer(2);
  const kept = new ArrayBuffer(2);
  const detached = new ArrayBuffer(2);
  detached.transfer();
  row('structuredClone.transferErrors', [
    cloneError(() => structuredClone(1, { transfer: [duplicate, duplicate] })),
    duplicate.byteLength,
    cloneError(() => structuredClone(1, { transfer: [{}] })),
    cloneError(() =>
      structuredClone(1, { transfer: [new SharedArrayBuffer(2)] }),
    ),
    cloneError(() => structuredClone(1, { transfer: 5 })),
    cloneError(() => structuredClone(1, { transfer: null })),
    cloneError(() => structuredClone(1, 5)),
    structuredClone(1, null),
    cloneError(() => structuredClone(1, { transfer: [detached] })),
    cloneError(() => structuredClone(detached)),
    cloneError(() => structuredClone({ f: () => {} }, { transfer: [kept] })),
    kept.byteLength,
  ]);
}

row('domException.constants', [
  Object.getOwnPropertyNames(DOMException)
    .filter((name) => /^[A-Z_]+$/.test(name))
    .map((name) => [name, DOMException[name]]),
  DOMException.prototype.ABORT_ERR,
  new DOMException('x', 'AbortError').DATA_CLONE_ERR,
  Object.getOwnPropertyDescriptor(DOMException, 'ABORT_ERR'),
]);
