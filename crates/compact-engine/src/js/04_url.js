// URL: WHATWG parsing in Rust, read-only components here. No setters and no
// `searchParams`.
// biome-ignore lint/suspicious/noRedundantUseStrict: the engine runs this file as a classic script
'use strict';

((core, internal) => {
  const ops = core.ops;

  const parse = (input, base) =>
    ops.op_engine_url_parse(
      String(input),
      base === undefined ? null : String(base),
    );

  class URL {
    #parts;

    constructor(input, base) {
      this.#parts = parse(input, base);
    }

    static canParse(input, base) {
      try {
        parse(input, base);
        return true;
      } catch {
        return false;
      }
    }

    get href() {
      return this.#parts.href;
    }

    get protocol() {
      return this.#parts.protocol;
    }

    get username() {
      return this.#parts.username;
    }

    get password() {
      return this.#parts.password;
    }

    get host() {
      return this.#parts.host;
    }

    get hostname() {
      return this.#parts.hostname;
    }

    get port() {
      return this.#parts.port;
    }

    get pathname() {
      return this.#parts.pathname;
    }

    get search() {
      return this.#parts.search;
    }

    get hash() {
      return this.#parts.hash;
    }

    get origin() {
      return this.#parts.origin;
    }

    toString() {
      return this.#parts.href;
    }

    toJSON() {
      return this.#parts.href;
    }
  }

  Object.defineProperty(URL.prototype, Symbol.toStringTag, {
    value: 'URL',
    configurable: true,
  });

  globalThis.URL = URL;
  internal.URL = URL;
})(globalThis.Deno.core, globalThis[Symbol.for('compact-engine.internal')]);
