// Deep equality after vitest's `equals`, and the asymmetric matchers it defers to.

const asymmetric = Symbol('compact-test.asymmetric');

/** Whether `value` is an asymmetric matcher such as `expect.any(Number)`. */
export function isAsymmetric(value) {
  return (
    value !== null &&
    typeof value === 'object' &&
    typeof value[asymmetric] === 'function'
  );
}
