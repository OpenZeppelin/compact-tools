// TextEncoder and TextDecoder (UTF-8 only), atob, btoa and DOMException.
// biome-ignore lint/suspicious/noRedundantUseStrict: the engine runs this file as a classic script
'use strict';

((core, internal) => {
  const ops = core.ops;

  // The legacy codes of the DOMException names that have one.
  const legacyCodes = {
    IndexSizeError: 1,
    HierarchyRequestError: 3,
    WrongDocumentError: 4,
    InvalidCharacterError: 5,
    NoModificationAllowedError: 7,
    NotFoundError: 8,
    NotSupportedError: 9,
    InvalidStateError: 11,
    SyntaxError: 12,
    InvalidModificationError: 13,
    NamespaceError: 14,
    InvalidAccessError: 15,
    TypeMismatchError: 17,
    SecurityError: 18,
    NetworkError: 19,
    AbortError: 20,
    URLMismatchError: 21,
    QuotaExceededError: 22,
    TimeoutError: 23,
    InvalidNodeTypeError: 24,
    DataCloneError: 25,
  };

  class DOMException extends Error {
    #name;

    constructor(message = '', name = 'Error') {
      super(String(message));
      this.#name = String(name);
    }

    get name() {
      return this.#name;
    }

    get code() {
      return legacyCodes[this.#name] ?? 0;
    }
  }

  const utf8Labels = new Set(['utf-8', 'utf8', 'unicode-1-1-utf-8']);

  /** The bytes of an ArrayBuffer or of any view on one. */
  const bytesOf = (input, name) => {
    if (ArrayBuffer.isView(input)) {
      return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
    }
    if (input instanceof ArrayBuffer || input instanceof SharedArrayBuffer) {
      return new Uint8Array(input);
    }
    throw internal.codedError(
      TypeError,
      'ERR_INVALID_ARG_TYPE',
      `The "${name}" argument must be an instance of ArrayBuffer or ArrayBufferView. Received ${internal.describe(input)}`,
    );
  };

  /** UTF-8 length of the code point starting at `index`, and its UTF-16 length. */
  const codePointLengths = (text, index) => {
    const point = text.codePointAt(index);
    if (point < 0x80) {
      return [1, 1];
    }
    if (point < 0x800) {
      return [2, 1];
    }
    if (point < 0x10000) {
      return [3, 1];
    }
    return [4, 2];
  };

  class TextEncoder {
    get encoding() {
      return 'utf-8';
    }

    encode(input = '') {
      return core.encode(String(input));
    }

    encodeInto(source, destination) {
      const text = String(source);
      const target = bytesOf(destination, 'dest');
      let read = 0;
      let written = 0;
      while (read < text.length) {
        const [bytes, units] = codePointLengths(text, read);
        if (written + bytes > target.length) {
          break;
        }
        target.set(core.encode(text.slice(read, read + units)), written);
        read += units;
        written += bytes;
      }
      return { read, written };
    }
  }

  class TextDecoder {
    #fatal;
    #ignoreBOM;

    constructor(label = 'utf-8', options = {}) {
      if (!utf8Labels.has(String(label).trim().toLowerCase())) {
        throw internal.codedError(
          RangeError,
          'ERR_ENCODING_NOT_SUPPORTED',
          `The "${label}" encoding is not supported`,
        );
      }
      this.#fatal = Boolean(options?.fatal);
      this.#ignoreBOM = Boolean(options?.ignoreBOM);
    }

    get encoding() {
      return 'utf-8';
    }

    get fatal() {
      return this.#fatal;
    }

    get ignoreBOM() {
      return this.#ignoreBOM;
    }

    decode(input) {
      if (input === undefined) {
        return '';
      }
      const text = ops.op_engine_utf8_decode(
        bytesOf(input, 'input'),
        this.#fatal,
      );
      return !this.#ignoreBOM && text.charCodeAt(0) === 0xfeff
        ? text.slice(1)
        : text;
    }
  }

  const base64Alphabet =
    'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';

  /** Base64 of a binary string (one byte per char), with padding. */
  const encodeBase64 = (binary, alphabet = base64Alphabet, pad = true) => {
    let out = '';
    for (let index = 0; index < binary.length; index += 3) {
      const a = binary.charCodeAt(index);
      const b = index + 1 < binary.length ? binary.charCodeAt(index + 1) : 0;
      const c = index + 2 < binary.length ? binary.charCodeAt(index + 2) : 0;
      const bits = (a << 16) | (b << 8) | c;
      out += alphabet[bits >> 18] + alphabet[(bits >> 12) & 63];
      if (index + 1 < binary.length) {
        out += alphabet[(bits >> 6) & 63];
      } else if (pad) {
        out += '=';
      }
      if (index + 2 < binary.length) {
        out += alphabet[bits & 63];
      } else if (pad) {
        out += '=';
      }
    }
    return out;
  };

  /** Bytes of base64 sextets (values 0 to 63), four to three, a partial tail kept. */
  const sextetsToBytes = (sextets) => {
    const bytes = [];
    for (let index = 0; index + 1 < sextets.length; index += 4) {
      const [a, b, c = 0, d = 0] = sextets.slice(index, index + 4);
      const bits = (a << 18) | (b << 12) | (c << 6) | d;
      bytes.push(bits >> 16);
      if (index + 2 < sextets.length) {
        bytes.push((bits >> 8) & 255);
      }
      if (index + 3 < sextets.length) {
        bytes.push(bits & 255);
      }
    }
    return bytes;
  };

  const invalidCharacter = (message) =>
    new DOMException(message, 'InvalidCharacterError');

  /** A string with one char per byte, built in chunks to bound the argument count. */
  const binaryString = (bytes) => {
    let out = '';
    for (let index = 0; index < bytes.length; index += 8192) {
      out += String.fromCharCode(...bytes.slice(index, index + 8192));
    }
    return out;
  };

  const btoa = (...args) => {
    if (args.length === 0) {
      throw internal.codedError(
        TypeError,
        'ERR_MISSING_ARGS',
        'The "data" argument must be specified',
      );
    }
    const text = String(args[0]);
    for (let index = 0; index < text.length; index += 1) {
      if (text.charCodeAt(index) > 255) {
        throw invalidCharacter('Invalid character');
      }
    }
    return encodeBase64(text);
  };

  // The forgiving-base64 decode of the HTML standard.
  const atob = (data) => {
    let text = String(data).replace(/[\t\n\f\r ]/g, '');
    if (text.length % 4 === 0) {
      text = text.replace(/={1,2}$/, '');
    }
    if (text.length % 4 === 1 || /[^A-Za-z0-9+/]/.test(text)) {
      throw invalidCharacter(
        'The string to be decoded is not correctly encoded.',
      );
    }
    const sextets = Array.from(text, (char) => base64Alphabet.indexOf(char));
    return binaryString(sextetsToBytes(sextets));
  };

  globalThis.TextEncoder = TextEncoder;
  globalThis.TextDecoder = TextDecoder;
  globalThis.DOMException = DOMException;
  globalThis.atob = atob;
  globalThis.btoa = btoa;

  internal.DOMException = DOMException;
  internal.bytesOf = bytesOf;
  internal.binaryString = binaryString;
  internal.encodeBase64 = encodeBase64;
  internal.sextetsToBytes = sextetsToBytes;
})(globalThis.Deno.core, globalThis[Symbol.for('compact-engine.internal')]);
