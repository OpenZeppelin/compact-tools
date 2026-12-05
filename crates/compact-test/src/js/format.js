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
/** Each wrapper's `valueOf`, which throws for any other receiver, and its quoting. */
const BOXES = [
  [Number.prototype.valueOf, false],
  [String.prototype.valueOf, true],
  [Boolean.prototype.valueOf, false],
];

/** Nesting below this depth shows as `[Object]` or `[Array]`. */
const MAX_DEPTH = 6;
const IDENTIFIER = /^[A-Za-z_$][\w$]*$/;
const SPECIFIER = /%([sdifjo#$%])/g;
const VARIABLE = /\$([$\w.]+)/g;
const DIGITS = /^\d+$/;

/** The key a failure's expected-against-received diff is stored under. */
export const diffKey = Symbol('compact-test.diff');

/** Multi-line rendering of a value for a diff; never throws. */
export function pretty(value) {
  try {
    return prettyAt(value, '', []);
  } catch {
    return '<unprintable value>';
  }
}

function prettyAt(value, indent, seen) {
  if (typeof value === 'string') return stringify(value);
  if (typeof value === 'number') return ObjectIs(value, -0) ? '-0' : `${value}`;
  if (!isObjectLikeValue(value) || isAsymmetric(value)) {
    return show(value, [], 0);
  }
  if (seen.includes(value)) return '[Circular]';
  if (value instanceof ErrorCtor || value instanceof DateCtor) {
    return show(value, [], 0);
  }
  if (value instanceof RegExpCtor) return StringCtor(value);
  const inner = `${indent}  `;
  const next = [...seen, value];
  const item = (member) => prettyAt(member, inner, next);
  const lines = [];
  let open = '';
  if (isArray(value) || (isView(value) && !(value instanceof DataViewCtor))) {
    open = `${isArray(value) ? 'Array' : className(value)} [`;
    for (let index = 0; index < value.length; index += 1) {
      lines.push(item(value[index]));
    }
  } else if (value instanceof MapCtor) {
    open = 'Map {';
    for (const [key, member] of value) {
      lines.push(`${item(key)} => ${item(member)}`);
    }
  } else if (value instanceof SetCtor) {
    open = 'Set {';
    for (const member of value) lines.push(item(member));
  } else {
    open = `${className(value) || 'Object'} {`;
    for (const key of ownKeys(value)) {
      if (getOwnPropertyDescriptor(value, key)?.enumerable) {
        const name = typeof key === 'symbol' ? key.toString() : stringify(key);
        lines.push(`${name}: ${item(value[key])}`);
      }
    }
  }
  const close = open.endsWith('[') ? ']' : '}';
  if (lines.length === 0) return `${open}${close}`;
  const body = lines.map((line) => `${inner}${line},\n`).join('');
  return `${open}\n${body}${indent}${close}`;
}

function isObjectLikeValue(value) {
  return value !== null && typeof value === 'object';
}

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
    // Elements show as `String` shows them: `0` for both zeros.
    const items = [];
    for (let index = 0; index < value.length; index += 1) {
      items.push(StringCtor(value[index]));
    }
    return list(className(value), items);
  }
  const boxed = showBoxed(value);
  if (boxed !== null) return boxed;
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
    return typeof value === 'string' ? cutTitleValue(value) : showPlain(value);
  });
}

/** Longest `$` string value vitest puts in a title uncut, in UTF-16 units. */
const TITLE_VALUE_LIMIT = 40;

/**
 * vitest's cut of a long `$` string value: its first 39 units and `…`, a high surrogate
 * left alone at the end dropped. `%s` values and template text are never cut.
 */
function cutTitleValue(text) {
  if (text.length <= TITLE_VALUE_LIMIT) return text;
  const head = text.slice(0, TITLE_VALUE_LIMIT - 1);
  const last = head.charCodeAt(head.length - 1);
  const whole = last >= 0xd800 && last <= 0xdbff ? head.slice(0, -1) : head;
  return `${whole}…`;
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

/** A `Number`, `String` or `Boolean` wrapper shows its primitive; null otherwise. */
function showBoxed(value) {
  for (const [unbox, quoted] of BOXES) {
    try {
      const primitive = StringCtor(unbox.call(value));
      return quoted ? `'${primitive}'` : primitive;
    } catch {}
  }
  return null;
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
