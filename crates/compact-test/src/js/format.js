// Value display for failure messages, after chai's inspect without its truncation.
import { isAsymmetric } from 'compact-test/internal/equals';

const ObjectIs = Object.is;
const getPrototypeOf = Object.getPrototypeOf;
const ownKeys = Reflect.ownKeys;
const getOwnPropertyDescriptor = Object.getOwnPropertyDescriptor;
const isArray = Array.isArray;
const isView = ArrayBuffer.isView;
const ObjectPrototype = Object.prototype;
const DataViewCtor = DataView;
const DateCtor = Date;
const ErrorCtor = Error;
const MapCtor = Map;
const PromiseCtor = Promise;
const RegExpCtor = RegExp;
const SetCtor = Set;
const NumberIsNaN = Number.isNaN;
const StringCtor = String;

/** Nesting below this depth shows as `[Object]` or `[Array]`. */
const MAX_DEPTH = 6;
const IDENTIFIER = /^[A-Za-z_$][\w$]*$/;

/** One-line display of any value; never throws. */
export function display(value) {
  try {
    return show(value, [], 0);
  } catch {
    return '<unprintable value>';
  }
}

/** `+0` and `-0` keep their sign, as chai shows them. */
export function showNumber(value) {
  if (ObjectIs(value, -0)) return '-0';
  if (value === 0) return '+0';
  return StringCtor(value);
}

/** A class instance's constructor name; empty for a plain object. */
export function className(value) {
  const proto = getPrototypeOf(value);
  if (proto === null || proto === ObjectPrototype) return '';
  const ctor = proto.constructor;
  return typeof ctor === 'function' && typeof ctor.name === 'string'
    ? ctor.name
    : '';
}

function show(value, seen, depth) {
  switch (typeof value) {
    case 'number':
      return showNumber(value);
    case 'bigint':
      return `${value}n`;
    case 'string':
      return `'${value}'`;
    case 'symbol':
      return value.toString();
    case 'function':
      return value.name ? `[Function ${value.name}]` : '[Function]';
    case 'undefined':
    case 'boolean':
      return StringCtor(value);
    default:
      return showObject(value, seen, depth);
  }
}

function showObject(value, seen, depth) {
  if (value === null) return 'null';
  if (isAsymmetric(value)) return value.toString();
  if (seen.includes(value)) return '[Circular]';
  if (depth > MAX_DEPTH) return isArray(value) ? '[Array]' : '[Object]';
  const inner = [...seen, value];
  const item = (member) => show(member, inner, depth + 1);
  if (value instanceof ErrorCtor) return showError(value);
  if (value instanceof DateCtor) {
    return NumberIsNaN(value.getTime()) ? 'Invalid Date' : value.toISOString();
  }
  if (value instanceof RegExpCtor) return StringCtor(value);
  if (value instanceof PromiseCtor) return 'Promise{}';
  if (isArray(value)) {
    const items = [];
    for (let index = 0; index < value.length; index += 1) {
      items.push(item(value[index]));
    }
    return list('', items);
  }
  if (isView(value) && !(value instanceof DataViewCtor)) {
    const items = [];
    for (let index = 0; index < value.length; index += 1) {
      items.push(item(value[index]));
    }
    return list(className(value), items);
  }
  if (value instanceof MapCtor) {
    const items = [];
    for (const [key, member] of value) {
      items.push(`${item(key)} => ${item(member)}`);
    }
    return braces(className(value), items);
  }
  if (value instanceof SetCtor) {
    const items = [];
    for (const member of value) items.push(item(member));
    return braces(className(value), items);
  }
  const items = [];
  for (const key of ownKeys(value)) {
    const descriptor = getOwnPropertyDescriptor(value, key);
    if (descriptor?.enumerable) {
      items.push(`${showKey(key)}: ${item(value[key])}`);
    }
  }
  return braces(className(value), items);
}

function showError(error) {
  const name = StringCtor(error.name);
  const message = StringCtor(error.message);
  return message === '' ? name : `${name}: ${message}`;
}

function showKey(key) {
  if (typeof key === 'symbol') return `[${key.toString()}]`;
  return IDENTIFIER.test(key) ? key : `'${key}'`;
}

function list(prefix, items) {
  return items.length === 0
    ? `${prefix}[]`
    : `${prefix}[ ${items.join(', ')} ]`;
}

function braces(prefix, items) {
  return items.length === 0
    ? `${prefix}{}`
    : `${prefix}{ ${items.join(', ')} }`;
}
