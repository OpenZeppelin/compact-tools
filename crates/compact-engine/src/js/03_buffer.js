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
    static from(value, encodingOrOffset, length) {
      if (typeof value === 'string') {
        return Buffer.#wrap(encode(value, encodingOf(encodingOrOffset)));
      }
      if (value instanceof ArrayBuffer || value instanceof SharedArrayBuffer) {
        const offset = encodingOrOffset === undefined ? 0 : +encodingOrOffset;
        const size = length === undefined ? value.byteLength - offset : +length;
        return new Buffer(value, offset, size);
      }
      if (ArrayBuffer.isView(value) || Array.isArray(value)) {
        const buffer = new Buffer(value.length);
        buffer.set(value);
        return buffer;
      }
      throw codedError(
        TypeError,
        'ERR_INVALID_ARG_TYPE',
        `The first argument must be of type string or an instance of Buffer, ArrayBuffer, or Array or an Array-like Object. ${describe(value)}`,
      );
    }

    static #wrap(bytes) {
      return new Buffer(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    }

    static alloc(size, fill, encoding) {
      const buffer = new Buffer(size);
      if (fill !== undefined && fill !== 0) {
        buffer.fill(fill, 0, size, encoding);
      }
      return buffer;
    }

    static allocUnsafe(size) {
      return new Buffer(size);
    }

    static concat(list, totalLength) {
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
      return value.byteLength;
    }

    static compare(a, b) {
      return a.compare(b);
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
      return this.compare(other) === 0;
    }

    compare(
      target,
      targetStart = 0,
      targetEnd = target.length,
      sourceStart = 0,
      sourceEnd = this.length,
    ) {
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
      let bytes = encode(String(text), resolved);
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

    fill(value, offset = 0, end = this.length, encoding = undefined) {
      let start = offset;
      let stop = end;
      let name = encoding;
      if (typeof start === 'string') {
        name = start;
        start = 0;
        stop = this.length;
      } else if (typeof stop === 'string') {
        name = stop;
        stop = this.length;
      }
      const target = plainBytes(this).subarray(start, stop);
      if (typeof value === 'number') {
        target.fill(value & 255);
        return this;
      }
      const pattern =
        typeof value === 'string'
          ? encode(value, encodingOf(name))
          : plainBytes(value);
      if (pattern.length === 0) {
        target.fill(0);
        return this;
      }
      for (let index = 0; index < target.length; index += 1) {
        target[index] = pattern[index % pattern.length];
      }
      return this;
    }

    toJSON() {
      return { type: 'Buffer', data: Array.from(this) };
    }
  }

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
