// `console`: log, info and debug write to stdout; warn, error and trace to stderr.
// Values print through a small inspect, not Node's `util.inspect`.
// biome-ignore lint/suspicious/noRedundantUseStrict: the engine runs this file as a classic script
'use strict';

((internal) => {
  const MAX_DEPTH = 2;

  const quote = (text) =>
    `'${text.replaceAll('\\', '\\\\').replaceAll("'", "\\'")}'`;

  const isIdentifier = (key) => /^[A-Za-z_$][\w$]*$/.test(key);

  const inspectKey = (key) => {
    if (typeof key === 'symbol') {
      return `[${String(key)}]`;
    }
    return isIdentifier(key) ? key : quote(key);
  };

  const inspectList = (open, items, close) =>
    items.length === 0
      ? `${open}${close}`
      : `${open} ${items.join(', ')} ${close}`;

  const inspect = (value, depth = 0, seen = new Set()) => {
    switch (typeof value) {
      case 'string':
        return depth === 0 ? value : quote(value);
      case 'number':
        return Object.is(value, -0) ? '-0' : String(value);
      case 'bigint':
        return `${value}n`;
      case 'function':
        return value.name
          ? `[Function: ${value.name}]`
          : '[Function (anonymous)]';
      case 'object':
        break;
      default:
        return String(value);
    }
    if (value === null) {
      return 'null';
    }
    if (value instanceof Error) {
      return value.stack ?? String(value);
    }
    if (seen.has(value)) {
      return '[Circular]';
    }
    if (ArrayBuffer.isView(value) && !(value instanceof DataView)) {
      const name = value.constructor.name;
      const items = Array.from(value, (item) => inspect(item, depth + 1, seen));
      return `${name}(${value.length}) ${inspectList('[', items, ']')}`;
    }
    const isArray = Array.isArray(value);
    if (depth > MAX_DEPTH) {
      return isArray ? '[Array]' : '[Object]';
    }
    seen.add(value);
    let text;
    if (isArray) {
      text = inspectList(
        '[',
        value.map((item) => inspect(item, depth + 1, seen)),
        ']',
      );
    } else {
      const entries = Reflect.ownKeys(value)
        .filter(
          (key) => Object.getOwnPropertyDescriptor(value, key)?.enumerable,
        )
        .map(
          (key) =>
            `${inspectKey(key)}: ${inspect(value[key], depth + 1, seen)}`,
        );
      text = inspectList('{', entries, '}');
    }
    seen.delete(value);
    return text;
  };

  const formatString = (arg) =>
    typeof arg === 'object' && arg !== null ? inspect(arg, 1) : inspect(arg);

  const formatNumber = (arg, parse) => {
    if (typeof arg === 'bigint') {
      return `${arg}n`;
    }
    if (typeof arg === 'symbol') {
      return 'NaN';
    }
    return String(parse(arg));
  };

  const substitutions = {
    s: formatString,
    d: (arg) => formatNumber(arg, Number),
    i: (arg) => formatNumber(arg, (n) => Number.parseInt(n, 10)),
    f: (arg) =>
      typeof arg === 'symbol' ? 'NaN' : String(Number.parseFloat(arg)),
    j: (arg) => JSON.stringify(arg),
    o: (arg) => inspect(arg, 1),
    O: (arg) => inspect(arg, 1),
  };

  /** Applies `%s %d %i %f %j %o %O %c %%` to a leading string, then appends the rest. */
  const format = (args) => {
    if (args.length === 0) {
      return '';
    }
    let rest = args;
    let head = '';
    if (typeof args[0] === 'string') {
      let next = 1;
      head = args[0].replace(/%([sdifjoOc%])/g, (match, letter) => {
        if (letter === '%') {
          return '%';
        }
        if (next >= args.length) {
          return match;
        }
        const arg = args[next];
        next += 1;
        return letter === 'c' ? '' : substitutions[letter](arg);
      });
      rest = args.slice(next);
      if (rest.length === 0) {
        return head;
      }
      return `${head} ${rest.map((arg) => inspect(arg)).join(' ')}`;
    }
    return rest.map((arg) => inspect(arg)).join(' ');
  };

  const writer =
    (isErr) =>
    (...args) => {
      internal.print(`${format(args)}\n`, isErr);
    };

  const trace = (...args) => {
    const frames = (new Error('trace').stack ?? '')
      .split('\n')
      .slice(2)
      .join('\n');
    const message = format(args);
    internal.print(`Trace${message ? `: ${message}` : ''}\n${frames}\n`, true);
  };

  globalThis.console = {
    log: writer(false),
    info: writer(false),
    debug: writer(false),
    warn: writer(true),
    error: writer(true),
    trace,
  };

  internal.inspect = inspect;
  internal.format = format;
})(globalThis[Symbol.for('compact-engine.internal')]);
