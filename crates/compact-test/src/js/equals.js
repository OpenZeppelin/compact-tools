// Deep equality after vitest's `equals`, and the asymmetric matchers it defers to.

const asymmetric = Symbol('compact-test.asymmetric');
const ObjectIs = Object.is;
const getPrototypeOf = Object.getPrototypeOf;
const getOwnPropertyDescriptor = Object.getOwnPropertyDescriptor;
const ownKeys = Reflect.ownKeys;
const isArray = Array.isArray;
const isView = ArrayBuffer.isView;
const reflectApply = Reflect.apply;
const objectToString = Object.prototype.toString;
const NumberIsInteger = Number.isInteger;
const AggregateErrorCtor = AggregateError;
const ArrayBufferCtor = ArrayBuffer;
const BigIntCtor = BigInt;
const BooleanCtor = Boolean;
const DataViewCtor = DataView;
const FunctionCtor = Function;
const ObjectCtor = Object;
const SymbolCtor = Symbol;
const DateCtor = Date;
const ErrorCtor = Error;
const MapCtor = Map;
const NumberCtor = Number;
const RegExpCtor = RegExp;
const SetCtor = Set;
const StringCtor = String;
const Uint8ArrayCtor = Uint8Array;
const URLCtor = URL;
const iterator = Symbol.iterator;

/** The largest array length, 2 ** 32 - 1: never itself an index. */
const MAX_LENGTH = 4294967295;

/** Whether `value` is an asymmetric matcher such as `expect.any(Number)`. */
export function isAsymmetric(value) {
  return (
    value !== null &&
    typeof value === 'object' &&
    typeof value[asymmetric] === 'function'
  );
}

/** An asymmetric matcher shown as `text` that accepts what `test` accepts. */
export function makeAsymmetric(text, test) {
  return {
    [asymmetric]: test,
    asymmetricMatch: test,
    toString: () => text,
  };
}

/**
 * Deep equality. Not strict: keys whose value is `undefined` are ignored, a hole equals
 * `undefined` and prototypes are ignored. Strict: none of that. Either way `-0` differs
 * from `0`, `NaN` equals `NaN`, functions compare by identity, objects need the same
 * class tag and iterables the same constructor.
 */
export function equals(a, b, strict) {
  return eq(a, b, strict, [], []);
}

function isObjectLike(value) {
  if (value === null) return false;
  return typeof value === 'object' || typeof value === 'function';
}

function eq(a, b, strict, aStack, bStack) {
  if (isAsymmetric(a) && !isAsymmetric(b)) return a[asymmetric](b);
  if (isAsymmetric(b) && !isAsymmetric(a)) return b[asymmetric](a);
  if (ObjectIs(a, b)) return true;
  if (typeof a !== typeof b || typeof a === 'function') return false;
  if (!isObjectLike(a) || !isObjectLike(b)) return false;
  // A pair already being compared is equal only at the same depth on both sides.
  for (let index = aStack.length - 1; index >= 0; index -= 1) {
    if (aStack[index] === a) return bStack[index] === b;
    if (bStack[index] === b) return false;
  }
  aStack.push(a);
  bStack.push(b);
  try {
    return eqObjects(a, b, strict, aStack, bStack);
  } finally {
    aStack.pop();
    bStack.pop();
  }
}

function sameClass(a, b, Ctor) {
  return a instanceof Ctor && b instanceof Ctor;
}

/** The class tag `Object.prototype.toString` gives `value`. */
function tagOf(value) {
  return reflectApply(objectToString, value, []);
}

function eqObjects(a, b, strict, aStack, bStack) {
  const inner = (x, y) => eq(x, y, strict, aStack, bStack);
  if (tagOf(a) !== tagOf(b)) return false;
  if (a instanceof DateCtor || b instanceof DateCtor) {
    return sameClass(a, b, DateCtor) && ObjectIs(a.getTime(), b.getTime());
  }
  if (a instanceof RegExpCtor || b instanceof RegExpCtor) {
    if (!sameClass(a, b, RegExpCtor)) return false;
    return a.source === b.source && a.flags === b.flags;
  }
  for (const Ctor of [NumberCtor, StringCtor, BooleanCtor]) {
    if (a instanceof Ctor || b instanceof Ctor) {
      return sameClass(a, b, Ctor) && ObjectIs(a.valueOf(), b.valueOf());
    }
  }
  if (a instanceof URLCtor || b instanceof URLCtor) {
    return sameClass(a, b, URLCtor) && a.href === b.href;
  }
  if (a instanceof ErrorCtor || b instanceof ErrorCtor) {
    if (!sameClass(a, b, ErrorCtor)) return false;
    if (getPrototypeOf(a) !== getPrototypeOf(b)) return false;
    if (a.name !== b.name || a.message !== b.message) return false;
    // `cause` counts only when the expected error has one, as in vitest.
    if (b.cause !== undefined && !inner(a.cause, b.cause)) return false;
    if (a instanceof AggregateErrorCtor && !inner(a.errors, b.errors)) {
      return false;
    }
  }
  if (strict && (isBytes(a) || isBytes(b)) && !sameBytes(a, b)) return false;
  if (isIterable(a) || isIterable(b)) {
    if (a.constructor !== b.constructor) return false;
    if (a instanceof MapCtor) return eqMaps(a, b, inner);
    if (a instanceof SetCtor) return eqSets(a, b, inner);
    const same = isArray(a) ? eqArrays(a, b, strict, inner) : eqViews(a, b);
    return same && eqKeys(a, b, strict, inner, true);
  }
  if (hasIterator(a) && hasIterator(b)) {
    if (a.constructor !== b.constructor || !eqMembers(a, b, inner)) {
      return false;
    }
  }
  if (strict && getPrototypeOf(a) !== getPrototypeOf(b)) return false;
  return eqKeys(a, b, strict, inner, false);
}

/** Own enumerable keys, array indices left out when `skipIndices`. */
function eqKeys(a, b, strict, inner, skipIndices) {
  const aKeys = keysOf(a, strict, skipIndices);
  const bKeys = keysOf(b, strict, skipIndices);
  if (aKeys.length !== bKeys.length) return false;
  for (const key of aKeys) {
    if (!bKeys.includes(key) || !inner(a[key], b[key])) return false;
  }
  return true;
}

/** Arrays, typed arrays, `Map` and `Set`: compared by their members. */
function isIterable(value) {
  if (isArray(value)) return true;
  if (isView(value)) return !(value instanceof DataViewCtor);
  return value instanceof MapCtor || value instanceof SetCtor;
}

function isBytes(value) {
  return value instanceof ArrayBufferCtor || value instanceof DataViewCtor;
}

/** Two `ArrayBuffer`s or two `DataView`s holding the same bytes. */
function sameBytes(a, b) {
  if (!isBytes(a) || getPrototypeOf(a) !== getPrototypeOf(b)) return false;
  const left = bytesOf(a);
  const right = bytesOf(b);
  if (left.length !== right.length) return false;
  for (let index = 0; index < left.length; index += 1) {
    if (left[index] !== right[index]) return false;
  }
  return true;
}

function bytesOf(value) {
  if (value instanceof DataViewCtor) {
    return new Uint8ArrayCtor(value.buffer, value.byteOffset, value.byteLength);
  }
  return new Uint8ArrayCtor(value);
}

/** Any other two iterables, member by member in order. */
function eqMembers(a, b, inner) {
  const left = a[iterator]();
  const right = b[iterator]();
  for (;;) {
    const x = left.next();
    const y = right.next();
    if (x.done || y.done) return BooleanCtor(x.done) === BooleanCtor(y.done);
    if (!inner(x.value, y.value)) return false;
  }
}

function eqArrays(a, b, strict, inner) {
  if (a.length !== b.length) return false;
  for (let index = 0; index < a.length; index += 1) {
    const inA = index in a;
    const inB = index in b;
    if (strict && inA !== inB) return false;
    if (!inner(a[index], b[index])) return false;
  }
  return true;
}

function eqViews(a, b) {
  if (a.length !== b.length) return false;
  for (let index = 0; index < a.length; index += 1) {
    if (!ObjectIs(a[index], b[index])) return false;
  }
  return true;
}

function eqMaps(a, b, inner) {
  if (a.size !== b.size) return false;
  for (const [key, value] of a) {
    if (b.has(key) && inner(value, b.get(key))) continue;
    let found = false;
    for (const [otherKey, otherValue] of b) {
      if (inner(key, otherKey) && inner(value, otherValue)) {
        found = true;
        break;
      }
    }
    if (!found) return false;
  }
  return true;
}

function eqSets(a, b, inner) {
  if (a.size !== b.size) return false;
  for (const member of a) {
    if (b.has(member)) continue;
    let found = false;
    for (const other of b) {
      if (inner(member, other)) {
        found = true;
        break;
      }
    }
    if (!found) return false;
  }
  return true;
}

/** Own enumerable string and symbol keys; not strict, those holding `undefined` drop. */
function keysOf(value, strict, skipIndices = false) {
  const keys = [];
  for (const key of ownKeys(value)) {
    if (skipIndices && isIndex(key)) continue;
    const descriptor = getOwnPropertyDescriptor(value, key);
    if (!descriptor?.enumerable) continue;
    if (!strict && value[key] === undefined) continue;
    keys.push(key);
  }
  return keys;
}

/** An array index: a canonical integer string below 2 ** 32 - 1. */
function isIndex(key) {
  if (typeof key !== 'string') return false;
  const index = NumberCtor(key);
  if (!NumberIsInteger(index) || index < 0 || index >= MAX_LENGTH) return false;
  return StringCtor(index) === key;
}

/** Whether `actual` holds every key of `expected`, recursively, as `toMatchObject` does. */
export function matchesObject(actual, expected) {
  if (isAsymmetric(expected)) return expected[asymmetric](actual);
  if (!isObjectLike(expected) || typeof expected === 'function') {
    return equals(actual, expected, false);
  }
  if (isArray(expected)) {
    if (!isArray(actual) || actual.length !== expected.length) return false;
    for (let index = 0; index < expected.length; index += 1) {
      if (!matchesObject(actual[index], expected[index])) return false;
    }
    return true;
  }
  if (isIterable(expected) || expected instanceof DateCtor) {
    return equals(actual, expected, false);
  }
  if (expected instanceof RegExpCtor || expected instanceof ErrorCtor) {
    return equals(actual, expected, false);
  }
  const keys = keysOf(expected, true);
  if (keys.length === 0) return true;
  if (!isObjectLike(actual)) return false;
  for (const key of keys) {
    if (!(key in actual)) return false;
    if (!matchesObject(actual[key], expected[key])) return false;
  }
  return true;
}

/** `expect.any(Ctor)`: a primitive of that type, or an instance of `Ctor`. */
export function any(Ctor) {
  return makeAsymmetric(`Any<${Ctor.name}>`, (other) => {
    switch (Ctor) {
      case StringCtor:
        return typeof other === 'string' || other instanceof Ctor;
      case NumberCtor:
        return typeof other === 'number' || other instanceof Ctor;
      case BooleanCtor:
        return typeof other === 'boolean' || other instanceof Ctor;
      case BigIntCtor:
        return typeof other === 'bigint' || other instanceof Ctor;
      case SymbolCtor:
        return typeof other === 'symbol' || other instanceof Ctor;
      case FunctionCtor:
        return typeof other === 'function';
      case ObjectCtor:
        return typeof other === 'object';
      default:
        return other instanceof Ctor;
    }
  });
}

/** Whether `value` can be iterated with `for...of`. */
export function hasIterator(value) {
  return isObjectLike(value) && typeof value[iterator] === 'function';
}
