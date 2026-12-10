// Buffer: the Node subset compact-runtime, simulators and specs use. A Buffer is a
// Uint8Array; `subarray` and `slice` share its memory.
// biome-ignore lint/suspicious/noRedundantUseStrict: the engine runs this file as a classic script
'use strict';

((core, internal) => {
  const ops = core.ops;
  const { codedError, describe } = internal;

  const base64UrlAlphabet =
    'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';

  // Both alphabets decode, as in Node; `=` ends the data.
  const sextetOf = (char) => {
    const code = char.charCodeAt(0);
    if (code >= 65 && code <= 90) {
      return code - 65;
    }
    if (code >= 97 && code <= 122) {
      return code - 71;
    }
    if (code >= 48 && code <= 57) {
      return code + 4;
    }
    if (char === '+' || char === '-') {
      return 62;
    }
    if (char === '/' || char === '_') {
      return 63;
    }
    return -1;
  };

  const encodings = new Map([
    ['utf8', 'utf8'],
    ['utf-8', 'utf8'],
    ['hex', 'hex'],
    ['base64', 'base64'],
    ['base64url', 'base64url'],
    ['latin1', 'latin1'],
    ['binary', 'latin1'],
    ['ascii', 'ascii'],
  ]);

  const encodingOf = (encoding) => {
    if (encoding === undefined || encoding === null) {
      return 'utf8';
    }
    const name = encodings.get(String(encoding).toLowerCase());
    if (name === undefined) {
      throw codedError(
        TypeError,
        'ERR_UNKNOWN_ENCODING',
        `Unknown encoding: ${encoding}`,
      );
    }
    return name;
  };

  const outOfRange = (name, range, received) =>
    codedError(
      RangeError,
      'ERR_OUT_OF_RANGE',
      `The value of "${name}" is out of range. It must be ${range}. Received ${received}`,
    );

  /** The bytes `text` encodes to. */
  const encode = (text, encoding) => {
    switch (encoding) {
      case 'utf8':
        return core.encode(text);
      case 'hex': {
        const bytes = [];
        for (let index = 0; index + 1 < text.length; index += 2) {
          const pair = text.slice(index, index + 2);
          if (!/^[0-9a-fA-F]{2}$/.test(pair)) {
            break;
          }
          bytes.push(Number.parseInt(pair, 16));
        }
        return Uint8Array.from(bytes);
      }
      case 'base64':
      case 'base64url': {
        const sextets = [];
        for (const char of text) {
          if (char === '=') {
            break;
          }
          const sextet = sextetOf(char);
          if (sextet >= 0) {
            sextets.push(sextet);
          }
        }
        return Uint8Array.from(internal.sextetsToBytes(sextets));
      }
      default:
        return Uint8Array.from(text, (char) => char.charCodeAt(0) & 255);
    }
  };

  /** The text `bytes` decode to. */
  const decode = (bytes, encoding) => {
    switch (encoding) {
      case 'utf8':
        return ops.op_engine_utf8_decode(bytes, false);
      case 'hex':
        return Array.from(bytes, (byte) =>
          byte.toString(16).padStart(2, '0'),
        ).join('');
      case 'base64':
        return internal.encodeBase64(internal.binaryString(bytes));
      case 'base64url':
        return internal.encodeBase64(
          internal.binaryString(bytes),
          base64UrlAlphabet,
          false,
        );
      case 'ascii':
        return internal.binaryString(bytes.map((byte) => byte & 127));
      default:
        return internal.binaryString(bytes);
    }
  };

  const plainBytes = (view) =>
    new Uint8Array(view.buffer, view.byteOffset, view.byteLength);

  const invalidArgType = (name, expected, value) =>
    codedError(
      TypeError,
      'ERR_INVALID_ARG_TYPE',
      `The "${name}" argument must be ${expected}. ${describe(value)}`,
    );

  const checkBytes = (value, name) => {
    if (!(value instanceof Uint8Array)) {
      throw invalidArgType(name, 'an instance of Buffer or Uint8Array', value);
    }
  };

  /** A number as Node's range errors print it: `_` groups digits past 2 ** 32. */
  const received = (number) =>
    Number.isInteger(number) && Math.abs(number) > 2 ** 32
      ? String(number).replace(/\B(?=(\d{3})+$)/g, '_')
      : internal.inspect(number);

  const checkSize = (size) => {
    if (typeof size !== 'number') {
      throw invalidArgType('size', 'of type number', size);
    }
    if (!(size >= 0 && size <= Number.MAX_SAFE_INTEGER)) {
      throw outOfRange(
        'size',
        `>= 0 && <= ${Number.MAX_SAFE_INTEGER}`,
        received(size),
      );
    }
  };

  /** Node's check of an offset, an end or a length: an integer from 0 to `max`. */
  const checkIndex = (value, name, max = Number.MAX_SAFE_INTEGER) => {
    if (typeof value !== 'number') {
      throw invalidArgType(name, 'of type number', value);
    }
    if (!Number.isInteger(value)) {
      throw outOfRange(name, 'an integer', received(value));
    }
    if (value < 0 || value > max) {
      throw outOfRange(name, `>= 0 && <= ${max}`, received(value));
    }
  };

  const outOfBounds = (name) =>
    codedError(
      RangeError,
      'ERR_BUFFER_OUT_OF_BOUNDS',
      `"${name}" is outside of buffer bounds`,
    );

  const invalidSource = (value) =>
    codedError(
      TypeError,
      'ERR_INVALID_ARG_TYPE',
      `The first argument must be of type string or an instance of Buffer, ArrayBuffer, or Array or an Array-like Object. ${describe(value)}`,
    );

  const invalidValue = (value) => {
    let received = internal.inspect(value);
    if (typeof value === 'string') {
      received = `'${value}'`;
    } else if (value instanceof Buffer) {
      received = `<Buffer ${decode(value, 'hex').replace(/(..)(?!$)/g, '$1 ')}>`;
    }
    return codedError(
      TypeError,
      'ERR_INVALID_ARG_VALUE',
      `The argument 'value' is invalid. Received ${received}`,
    );
  };

  /** Node's start index for a search of `needle` bytes from `offset`; -1 for none. */
  const searchStart = (length, offset, needle, forward) => {
    if (offset < 0) {
      if (offset + length >= 0) {
        return length + offset;
      }
      return forward || needle === 0 ? 0 : -1;
    }
    if (offset + needle <= length) {
      return offset;
    }
    if (needle === 0) {
      return length;
    }
    return forward ? -1 : length - 1;
  };

  const matchesAt = (haystack, needle, at) => {
    for (let index = 0; index < needle.length; index += 1) {
      if (haystack[at + index] !== needle[index]) {
        return false;
      }
    }
    return true;
  };

  /** `indexOf` and `lastIndexOf` as Node runs them: string, bytes or a byte value. */
  const search = (buffer, value, byteOffset, encoding, forward) => {
    let offset = byteOffset;
    let name = encoding;
    if (typeof offset === 'string') {
      name = offset;
      offset = undefined;
    }
    offset = Math.trunc(Math.min(Math.max(+offset, -0x80000000), 0x7fffffff));
    const haystack = plainBytes(buffer);
    if (Number.isNaN(offset)) {
      offset = forward ? 0 : haystack.length;
    }
    let needle;
    if (typeof value === 'number') {
      needle = Uint8Array.of((value >>> 0) & 255);
    } else if (typeof value === 'string') {
      needle = encode(value, encodingOf(name));
    } else if (value instanceof Uint8Array) {
      needle = plainBytes(value);
    } else {
      throw invalidArgType(
        'value',
        'one of type number or string or an instance of Buffer or Uint8Array',
        value,
      );
    }
    const start = searchStart(haystack.length, offset, needle.length, forward);
    if (needle.length === 0) {
      return start;
    }
    if (start < 0 || needle.length > haystack.length) {
      return -1;
    }
    if (forward) {
      for (let at = start; at + needle.length <= haystack.length; at += 1) {
        if (matchesAt(haystack, needle, at)) {
          return at;
        }
      }
      return -1;
    }
    for (
      let at = Math.min(start, haystack.length - needle.length);
      at >= 0;
      at -= 1
    ) {
      if (matchesAt(haystack, needle, at)) {
        return at;
      }
    }
    return -1;
  };

  const checkOffset = (buffer, offset, size) => {
    if (!Number.isInteger(offset)) {
      throw codedError(
        RangeError,
        'ERR_OUT_OF_RANGE',
        `The value of "offset" is out of range. It must be an integer. Received ${offset}`,
      );
    }
    if (buffer.length < size) {
      throw codedError(
        RangeError,
        'ERR_BUFFER_OUT_OF_BOUNDS',
        'Attempt to access memory outside buffer bounds',
      );
    }
    if (offset < 0 || offset > buffer.length - size) {
      throw outOfRange('offset', `>= 0 and <= ${buffer.length - size}`, offset);
    }
  };

  /** Numbers are coerced, as Node does; a BigInt write takes only a BigInt. */
  const checkValue = (value, max) => {
    if (typeof max === 'bigint') {
      if (typeof value !== 'bigint') {
        throw codedError(
          TypeError,
          'ERR_INVALID_ARG_TYPE',
          `The "value" argument must be of type bigint. ${describe(value)}`,
        );
      }
      if (value < 0n || value > max) {
        throw outOfRange('value', '>= 0n and < 2n ** 64n', `${value}n`);
      }
      return value;
    }
    const number = +value;
    if (number < 0 || number > max) {
      throw outOfRange('value', `>= 0 and <= ${max}`, number);
    }
    return number;
  };

  const view = (buffer) =>
    new DataView(buffer.buffer, buffer.byteOffset, buffer.byteLength);

  const reader = (size, read) =>
    function (offset = 0) {
      checkOffset(this, offset, size);
      return read(view(this), offset);
    };

  const writer = (size, max, write) =>
    function (value, offset = 0) {
      const checked = checkValue(value, max);
      checkOffset(this, offset, size);
      write(view(this), offset, checked);
      return offset + size;
    };

  class Buffer extends Uint8Array {
    /**
     * Node's deprecated constructor: a number allocates, anything else is read as
     * `Buffer.from` reads it, with the same checks.
     */
    constructor(value, encodingOrOffset, length) {
      if (typeof value === 'number') {
        if (typeof encodingOrOffset === 'string') {
          throw invalidArgType('string', 'of type string', value);
        }
        checkSize(value);
        super(value);
      } else if (typeof value === 'string') {
        super(encode(value, encodingOf(encodingOrOffset)));
      } else if (
        value instanceof ArrayBuffer ||
        value instanceof SharedArrayBuffer
      ) {
        const offset = Number.isNaN(+encodingOrOffset) ? 0 : +encodingOrOffset;
        const room = value.byteLength - offset;
        if (room < 0) {
          throw outOfBounds('offset');
        }
        const size = length === undefined ? room : Math.max(0, +length || 0);
        if (size > room) {
          throw outOfBounds('length');
        }
        super(value, offset, size);
      } else if (ArrayBuffer.isView(value) || Array.isArray(value)) {
        super(value.length);
        this.set(value);
      } else {
        throw invalidSource(value);
      }
    }

    static from(value, encodingOrOffset, length) {
      if (typeof value === 'string') {
        return Buffer.#wrap(encode(value, encodingOf(encodingOrOffset)));
      }
      if (typeof value === 'number') {
        throw invalidSource(value);
      }
      return new Buffer(value, encodingOrOffset, length);
    }

    static #wrap(bytes) {
      return new Buffer(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    }

    static alloc(size, fill, encoding) {
      checkSize(size);
      const buffer = new Buffer(size);
      if (fill !== undefined && fill !== 0 && buffer.length > 0) {
        buffer.fill(fill, 0, buffer.length, encoding);
      }
      return buffer;
    }

    static allocUnsafe(size) {
      checkSize(size);
      return new Buffer(size);
    }

    static concat(list, totalLength) {
      if (!Array.isArray(list)) {
        throw invalidArgType('list', 'an instance of Array', list);
      }
      if (list.length === 0) {
        return new Buffer(0);
      }
      if (totalLength !== undefined) {
        checkIndex(totalLength, 'length');
      }
      for (const [index, item] of list.entries()) {
        checkBytes(item, `list[${index}]`);
      }
      const total =
        totalLength ?? list.reduce((sum, item) => sum + item.length, 0);
      const out = new Buffer(total);
      let offset = 0;
      for (const item of list) {
        if (offset >= total) {
          break;
        }
        const bytes = plainBytes(item).subarray(0, total - offset);
        out.set(bytes, offset);
        offset += bytes.length;
      }
      return out;
    }

    static isBuffer(value) {
      return value instanceof Buffer;
    }

    static byteLength(value, encoding) {
      if (typeof value === 'string') {
        return encode(value, encodingOf(encoding)).length;
      }
      if (
        ArrayBuffer.isView(value) ||
        value instanceof ArrayBuffer ||
        value instanceof SharedArrayBuffer
      ) {
        return value.byteLength;
      }
      throw invalidArgType(
        'string',
        'of type string or an instance of Buffer or ArrayBuffer',
        value,
      );
    }

    static compare(a, b) {
      checkBytes(a, 'buf1');
      checkBytes(b, 'buf2');
      return Buffer.prototype.compare.call(a, b);
    }

    toString(encoding, start = 0, end = this.length) {
      const from = Math.max(0, start);
      const to = Math.min(this.length, end);
      if (to <= from) {
        return '';
      }
      return decode(plainBytes(this).subarray(from, to), encodingOf(encoding));
    }

    equals(other) {
      checkBytes(other, 'otherBuffer');
      return this.compare(other) === 0;
    }

    compare(
      target,
      targetStart = 0,
      targetEnd = target?.length,
      sourceStart = 0,
      sourceEnd = this.length,
    ) {
      checkBytes(target, 'target');
      const a = plainBytes(this).subarray(sourceStart, sourceEnd);
      const b = plainBytes(target).subarray(targetStart, targetEnd);
      const shared = Math.min(a.length, b.length);
      for (let index = 0; index < shared; index += 1) {
        if (a[index] !== b[index]) {
          return a[index] < b[index] ? -1 : 1;
        }
      }
      return Math.sign(a.length - b.length);
    }

    copy(target, targetStart = 0, sourceStart = 0, sourceEnd = this.length) {
      checkBytes(target, 'target');
      const source = plainBytes(this).subarray(sourceStart, sourceEnd);
      const room = Math.max(0, target.length - targetStart);
      const count = Math.min(source.length, room);
      plainBytes(target).set(source.subarray(0, count), targetStart);
      return count;
    }

    slice(start, end) {
      return this.subarray(start, end);
    }

    write(text, offset, length, encoding) {
      if (typeof text !== 'string') {
        throw codedError(
          TypeError,
          'ERR_INVALID_ARG_TYPE',
          'argument must be a string',
        );
      }
      let at = offset;
      let size = length;
      let name = encoding;
      if (typeof at === 'string') {
        name = at;
        at = 0;
        size = undefined;
      } else if (typeof size === 'string') {
        name = size;
        size = undefined;
      }
      at = at ?? 0;
      const room = this.length - at;
      const limit = Math.min(room, size ?? room);
      const resolved = encodingOf(name);
      let bytes = encode(text, resolved);
      if (bytes.length > limit) {
        let cut = limit;
        // A multi-byte UTF-8 character is written whole or not at all.
        while (resolved === 'utf8' && cut > 0 && (bytes[cut] & 0xc0) === 0x80) {
          cut -= 1;
        }
        bytes = bytes.subarray(0, cut);
      }
      plainBytes(this).set(bytes, at);
      return bytes.length;
    }

    /** A string, bytes or a number (other values coerce to one), as Node fills. */
    fill(value, offset, end, encoding) {
      let start = offset;
      let stop = end;
      let name = encoding;
      if (typeof value === 'string') {
        if (start === undefined || typeof start === 'string') {
          name = start;
          start = 0;
          stop = this.length;
        } else if (typeof stop === 'string') {
          name = stop;
          stop = this.length;
        }
        name = encodingOf(name);
      }
      // As in Node, an omitted offset fills the whole buffer, whatever `end` says.
      if (start === undefined) {
        start = 0;
        stop = this.length;
      } else {
        checkIndex(start, 'offset');
        if (stop === undefined) {
          stop = this.length;
        } else {
          checkIndex(stop, 'end', this.length);
        }
        if (start >= stop) {
          return this;
        }
      }
      const target = plainBytes(this).subarray(start, stop);
      if (typeof value === 'string' && value === '') {
        target.fill(0);
        return this;
      }
      if (typeof value !== 'string' && !(value instanceof Uint8Array)) {
        target.fill(+value & 255);
        return this;
      }
      const pattern =
        typeof value === 'string' ? encode(value, name) : plainBytes(value);
      if (pattern.length === 0) {
        throw invalidValue(value);
      }
      for (let index = 0; index < target.length; index += 1) {
        target[index] = pattern[index % pattern.length];
      }
      return this;
    }

    toJSON() {
      return { type: 'Buffer', data: Array.from(this) };
    }

    indexOf(value, byteOffset, encoding) {
      return search(this, value, byteOffset, encoding, true);
    }

    lastIndexOf(value, byteOffset, encoding) {
      return search(this, value, byteOffset, encoding, false);
    }

    includes(value, byteOffset, encoding) {
      return search(this, value, byteOffset, encoding, true) !== -1;
    }
  }
  Object.defineProperty(Buffer.prototype, 'toLocaleString', {
    value: Buffer.prototype.toString,
    writable: true,
    configurable: true,
  });

  const methods = {
    readUInt8: reader(1, (data, offset) => data.getUint8(offset)),
    readUInt16LE: reader(2, (data, offset) => data.getUint16(offset, true)),
    readUInt16BE: reader(2, (data, offset) => data.getUint16(offset, false)),
    readUInt32LE: reader(4, (data, offset) => data.getUint32(offset, true)),
    readUInt32BE: reader(4, (data, offset) => data.getUint32(offset, false)),
    readBigUInt64LE: reader(8, (data, offset) =>
      data.getBigUint64(offset, true),
    ),
    readBigUInt64BE: reader(8, (data, offset) =>
      data.getBigUint64(offset, false),
    ),
    writeUInt8: writer(1, 0xff, (data, offset, value) =>
      data.setUint8(offset, value),
    ),
    writeUInt16LE: writer(2, 0xffff, (data, offset, value) =>
      data.setUint16(offset, value, true),
    ),
    writeUInt16BE: writer(2, 0xffff, (data, offset, value) =>
      data.setUint16(offset, value, false),
    ),
    writeUInt32LE: writer(4, 0xffffffff, (data, offset, value) =>
      data.setUint32(offset, value, true),
    ),
    writeUInt32BE: writer(4, 0xffffffff, (data, offset, value) =>
      data.setUint32(offset, value, false),
    ),
    writeBigUInt64LE: writer(8, 2n ** 64n - 1n, (data, offset, value) =>
      data.setBigUint64(offset, value, true),
    ),
    writeBigUInt64BE: writer(8, 2n ** 64n - 1n, (data, offset, value) =>
      data.setBigUint64(offset, value, false),
    ),
  };
  for (const [name, method] of Object.entries(methods)) {
    Object.defineProperty(Buffer.prototype, name, {
      value: method,
      writable: true,
      configurable: true,
    });
  }

  globalThis.Buffer = Buffer;
  internal.Buffer = Buffer;
})(globalThis.Deno.core, globalThis[Symbol.for('compact-engine.internal')]);
