// The `crypto` global: getRandomValues and randomUUID from OS entropy. `subtle` is
// absent. The engine's own callers use the captured `fillRandom`, so a script that
// wraps `crypto.getRandomValues` sees only the calls Node would make through it.
// biome-ignore lint/suspicious/noRedundantUseStrict: the engine runs this file as a classic script
'use strict';

((core, internal) => {
  const ops = core.ops;
  const { DOMException } = internal;

  const MAX_ENTROPY = 65_536;

  const integerArrays = [
    Int8Array,
    Uint8Array,
    Uint8ClampedArray,
    Int16Array,
    Uint16Array,
    Int32Array,
    Uint32Array,
    BigInt64Array,
    BigUint64Array,
  ];

  /** Fills `view` with OS entropy and returns it. */
  const fillRandom = (view) => {
    ops.op_engine_random_fill(
      new Uint8Array(view.buffer, view.byteOffset, view.byteLength),
    );
    return view;
  };

  const getRandomValues = (array) => {
    if (!integerArrays.some((Type) => array instanceof Type)) {
      throw new DOMException(
        'The data argument must be an integer-type TypedArray',
        'TypeMismatchError',
      );
    }
    if (array.byteLength > MAX_ENTROPY) {
      throw new DOMException(
        'The requested length exceeds 65,536 bytes',
        'QuotaExceededError',
      );
    }
    return fillRandom(array);
  };

  const hex = (bytes) =>
    Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');

  /** A version 4 UUID. */
  const randomUUID = () => {
    const bytes = fillRandom(new Uint8Array(16));
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const text = hex(bytes);
    return [
      text.slice(0, 8),
      text.slice(8, 12),
      text.slice(12, 16),
      text.slice(16, 20),
      text.slice(20),
    ].join('-');
  };

  const crypto = { getRandomValues, randomUUID };

  globalThis.crypto = crypto;
  internal.crypto = crypto;
  internal.fillRandom = fillRandom;
  internal.randomUUID = randomUUID;
})(globalThis.Deno.core, globalThis[Symbol.for('compact-engine.internal')]);
