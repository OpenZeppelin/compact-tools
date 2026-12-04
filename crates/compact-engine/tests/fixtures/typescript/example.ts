export interface Point {
  x: number;
  y: number;
}

type Pair<T> = [T, T];

export function distance([from, to]: Pair<Point>): number {
  return Math.hypot(to.x - from.x, to.y - from.y);
}
