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
const NumberCtor = Number;
const NumberParseFloat = Number.parseFloat;
const NumberParseInt = Number.parseInt;
const StringCtor = String;
const stringify = JSON.stringify;
const objectToString = Object.prototype.toString;

/** Nesting below this depth shows as `[Object]` or `[Array]`. */
const MAX_DEPTH = 6;
const IDENTIFIER = /^[A-Za-z_$][\w$]*$/;
const SPECIFIER = /%([sdifjo#$%])/g;
const VARIABLE = /\$([$\w.]+)/g;
const DIGITS = /^\d+$/;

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

/**
 * An `each` title: `%s %d %i %f %j %o %#` `%$` and `%%` take the row's values in turn,
 * then `$name` and `$a.b` read an object row, after vitest's `formatTitle`.
 */
export function formatTitle(template, items, index) {
  let next = 0;
  const formatted = template.replace(SPECIFIER, (_match, spec) => {
    if (spec === '%') return '%';
    if (spec === '#') return StringCtor(index);
    if (spec === '$') return StringCtor(index + 1);
    const value = items[next];
    next += 1;
    return formatValue(spec, value);
  });
  const first = items[0];
  const objectRow = objectTag(first) === '[object Object]';
  return formatted.replace(VARIABLE, (match, key) => {
    const numeric = DIGITS.test(key);
    if (!objectRow && !numeric) return match;
    const value = objectRow ? readPath(first, key) : items[NumberCtor(key)];
    return typeof value === 'string' ? value : showPlain(value);
  });
}

function objectTag(value) {
  return objectToString.call(value);
}

function readPath(value, path) {
  let at = value;
  for (const key of path.split('.')) {
    if (at === null || at === undefined) return undefined;
    at = at[key];
  }
  return at;
}

function formatValue(spec, value) {
  if (spec === 's') return showPlain(value);
  if (spec === 'o') {
    return typeof value === 'string' ? `'${value}'` : showPlain(value);
  }
  if (spec === 'j') return StringCtor(stringify(value));
  if (typeof value === 'bigint') {
    return spec === 'f' ? StringCtor(NumberCtor(value)) : `${value}n`;
  }
  if (typeof value === 'symbol') return 'NaN';
  if (spec === 'd') return StringCtor(NumberCtor(value));
  if (spec === 'i') return StringCtor(NumberParseInt(value));
  if (ObjectIs(value, -0)) return '-0';
  return StringCtor(NumberParseFloat(value));
}

/** `%s`: strings bare, `-0` kept, a class instance as `Name { ... }`. */
function showPlain(value) {
  switch (typeof value) {
    case 'string':
      return value;
    case 'number':
      return ObjectIs(value, -0) ? '-0' : StringCtor(value);
    case 'bigint':
      return `${value}n`;
    case 'symbol':
      return value.toString();
    case 'object':
      return showPlainObject(value);
    default:
      return value === undefined || typeof value === 'boolean'
        ? StringCtor(value)
        : display(value);
  }
}

function showPlainObject(value) {
  if (value === null) return 'null';
  if (isView(value) && !(value instanceof DataViewCtor)) {
    return StringCtor(value);
  }
  const shown = display(value);
  const name = className(value);
  if (name !== '' && shown.startsWith(`${name}{`)) {
    return `${name} ${shown.slice(name.length)}`;
  }
  return shown;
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
