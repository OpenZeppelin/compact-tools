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

  // The legacy code constants, in code order from 1, on the class and its prototype.
  const legacyConstants = [
    'INDEX_SIZE_ERR',
    'DOMSTRING_SIZE_ERR',
    'HIERARCHY_REQUEST_ERR',
    'WRONG_DOCUMENT_ERR',
    'INVALID_CHARACTER_ERR',
    'NO_DATA_ALLOWED_ERR',
    'NO_MODIFICATION_ALLOWED_ERR',
    'NOT_FOUND_ERR',
    'NOT_SUPPORTED_ERR',
    'INUSE_ATTRIBUTE_ERR',
    'INVALID_STATE_ERR',
    'SYNTAX_ERR',
    'INVALID_MODIFICATION_ERR',
    'NAMESPACE_ERR',
    'INVALID_ACCESS_ERR',
    'VALIDATION_ERR',
    'TYPE_MISMATCH_ERR',
    'SECURITY_ERR',
    'NETWORK_ERR',
    'ABORT_ERR',
    'URL_MISMATCH_ERR',
    'QUOTA_EXCEEDED_ERR',
    'TIMEOUT_ERR',
    'INVALID_NODE_TYPE_ERR',
    'DATA_CLONE_ERR',
  ];
  for (const [index, name] of legacyConstants.entries()) {
    const constant = { value: index + 1, enumerable: true };
    Object.defineProperty(DOMException, name, constant);
    Object.defineProperty(DOMException.prototype, name, constant);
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

  // The second-byte range each lead byte allows, where it is narrower than 80-BF.
  const secondByteRanges = {
    0xe0: [0xa0, 0xbf],
    0xed: [0x80, 0x9f],
    0xf0: [0x90, 0xbf],
    0xf4: [0x80, 0x8f],
  };

  /** Length of a valid but incomplete UTF-8 sequence ending `bytes`, else 0. */
  const incompleteTail = (bytes) => {
    for (let back = 1; back <= Math.min(3, bytes.length); back += 1) {
      const lead = bytes[bytes.length - back];
      if ((lead & 0xc0) === 0x80) {
        continue;
      }
      let need = 0;
      if (lead >= 0xc2 && lead <= 0xdf) {
        need = 2;
      } else if (lead >= 0xe0 && lead <= 0xef) {
        need = 3;
      } else if (lead >= 0xf0 && lead <= 0xf4) {
        need = 4;
      }
      if (need <= back) {
        return 0;
      }
      const [low, high] = secondByteRanges[lead] ?? [0x80, 0xbf];
      const second = bytes[bytes.length - back + 1];
      return back === 1 || (second >= low && second <= high) ? back : 0;
    }
    return 0;
  };

  class TextDecoder {
    #fatal;
    #ignoreBOM;
    // Bytes of a character split across `stream: true` calls, and whether no text has
    // been returned since the stream began (a BOM is stripped only there).
    #pending = new Uint8Array(0);
    #atStart = true;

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

    /** With `stream: true`, a character split at the end waits for the next call. */
    decode(input, options) {
      const given =
        input === undefined ? new Uint8Array(0) : bytesOf(input, 'input');
      let bytes = given;
      if (this.#pending.length > 0) {
        bytes = new Uint8Array(this.#pending.length + given.length);
        bytes.set(this.#pending);
        bytes.set(given, this.#pending.length);
      }
      const stream = Boolean(options?.stream);
      const held = stream ? incompleteTail(bytes) : 0;
      let text;
      try {
        text = ops.op_engine_utf8_decode(
          bytes.subarray(0, bytes.length - held),
          this.#fatal,
        );
      } catch (error) {
        this.#pending = new Uint8Array(0);
        this.#atStart = true;
        throw error;
      }
      this.#pending = bytes.slice(bytes.length - held);
      const produced = text !== '';
      if (this.#atStart && !this.#ignoreBOM && text.charCodeAt(0) === 0xfeff) {
        text = text.slice(1);
      }
      this.#atStart = stream ? this.#atStart && !produced : true;
      return text;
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

  // Node's tag: a read-only data property on the prototype.
  for (const type of [TextEncoder, TextDecoder, DOMException]) {
    Object.defineProperty(type.prototype, Symbol.toStringTag, {
      value: type.name,
      configurable: true,
    });
  }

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
