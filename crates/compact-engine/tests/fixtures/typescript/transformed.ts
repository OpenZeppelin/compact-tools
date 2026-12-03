// Enums, namespaces and parameter properties need code, so this file takes the
// Transform pass.

export enum Color {
  Red = 0,
  Green = 1,
}

export namespace Units {
  export const scale = 1000;
}

export class Holder {
  tag!: string;
  constructor(private readonly amount: number) {}
  value(): number {
    return this.amount;
  }
}

class Base {
  constructor() {
    this.setup();
  }
  setup(): void {
    (this as { x?: number }).x = 1;
  }
}

export class Sub extends Base {
  x!: number;
}

export class Plain {
  y: number | undefined;
}

export function boom(): never {
  throw new Error('transformed boom');
}

// Under define semantics the field initialiser runs before the parameter property is
// assigned.
export class Ordered {
  doubled = this.amount * 2;
  constructor(private readonly amount: number) {}
}
