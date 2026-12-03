// Strip-only: every construct here is erasable. The `.js` specifier names the `.ts` file.
import type { Shape } from './shapes.ts';
import { Color, Holder, Ordered, Plain, Sub, Units } from './transformed.js';

class Base {
  constructor() {
    this.setup();
  }
  setup(): void {
    (this as { x?: number }).x = 1;
  }
}

class StrippedSub extends Base {
  x!: number;
}

class StrippedPlain {
  y: number | undefined;
}

const identity = <T>(value: T): T => value;

const square = { kind: 'square', side: 2 } satisfies Shape;
const sides = [3, 4] as const;

/** One `[row, value]` pair per behaviour, in a fixed order. */
export function values(): [string, unknown][] {
  return [
    ['strip.subclassFieldShadows', String(new StrippedSub().x)],
    ['strip.fieldIsOwn', Object.hasOwn(new StrippedPlain(), 'y')],
    ['strip.genericCall', identity<number>(5)],
    ['strip.satisfies', square.side],
    ['strip.asConst', sides.length],
    ['transform.enum', Color.Green],
    ['transform.enumReverse', Color[1]],
    ['transform.namespace', Units.scale],
    ['transform.parameterProperty', new Holder(7).value()],
    ['transform.definiteFieldIsOwn', Object.hasOwn(new Holder(1), 'tag')],
    ['transform.subclassFieldShadows', String(new Sub().x)],
    ['transform.fieldIsOwn', Object.hasOwn(new Plain(), 'y')],
    ['transform.fieldInitialiserRunsFirst', String(new Ordered(2).doubled)],
  ];
}
