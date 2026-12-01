// A small property runner in fast-check's shape (fc.assert(fc.property(arbitrary…, predicate))), because fast-check
// isn't in node_modules and this port adds no npm package by itself: swapping to fast-check later is renaming
// `gen.*` to `fc.*`. Seeded and repeatable: a failure prints its seed and the case, and PROPERTY_SEED replays it.
// No shrinking: the generators keep cases small instead.
import { expect } from "vitest";

/** A seeded generator of one kind of value. */
export type Arbitrary<T> = (random: Random) => T;

/** mulberry32: a small, well-spread 32-bit PRNG. */
export class Random {
  constructor(private state: number) {}
  next(): number {
    this.state = (this.state + 0x6d2b79f5) | 0;
    let t = this.state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  }
  /** A whole number in [min, max]. */
  int(min: number, max: number): number {
    return min + Math.floor(this.next() * (max - min + 1));
  }
}

export const gen = {
  integer:
    ({ min = -1000, max = 1000 }: { min?: number; max?: number } = {}): Arbitrary<number> =>
    (r) =>
      r.int(min, max),
  boolean: (): Arbitrary<boolean> => (r) => r.next() < 0.5,
  constantFrom:
    <T>(...values: readonly T[]): Arbitrary<T> =>
    (r) =>
      values[r.int(0, values.length - 1)],
  array:
    <T>(item: Arbitrary<T>, { minLength = 0, maxLength = 8 }: { minLength?: number; maxLength?: number } = {}): Arbitrary<T[]> =>
    (r) =>
      Array.from({ length: r.int(minLength, maxLength) }, () => item(r)),
  /** A string of `chars`, its length in [minLength, maxLength]. */
  string:
    ({
      chars = "abcdefghijklmnopqrstuvwxyz",
      minLength = 0,
      maxLength = 8,
    }: {
      chars?: string;
      minLength?: number;
      maxLength?: number;
    } = {}): Arbitrary<string> =>
    (r) =>
      Array.from({ length: r.int(minLength, maxLength) }, () => chars[r.int(0, chars.length - 1)]).join(""),
  tuple:
    <T extends unknown[]>(...items: { [K in keyof T]: Arbitrary<T[K]> }): Arbitrary<T> =>
    (r) =>
      items.map((item) => item(r)) as T,
  map:
    <T, U>(arbitrary: Arbitrary<T>, f: (value: T) => U): Arbitrary<U> =>
    (r) =>
      f(arbitrary(r)),
};

/**
 * Checks `predicate` on `runs` cases drawn from `arbitrary`; it holds when it returns anything but `false` and doesn't
 * throw. The seed is PROPERTY_SEED when set, else fixed per property name, so a run is the same everywhere.
 */
export function holds<T>(name: string, arbitrary: Arbitrary<T>, predicate: (value: T) => unknown, runs = 200): void {
  const seed = Number(process.env.PROPERTY_SEED ?? [...name].reduce((h, c) => Math.imul(h ^ c.charCodeAt(0), 16777619) >>> 0, 2166136261));
  const random = new Random(seed);
  for (let run = 0; run < runs; run++) {
    const value = arbitrary(random);
    let failure: unknown = null;
    try {
      if (predicate(value) === false) failure = "returned false";
    } catch (error) {
      failure = error;
    }
    if (failure !== null)
      expect.fail(
        `"${name}" fails on run ${run} (PROPERTY_SEED=${seed}) for ${JSON.stringify(value)}: ${failure instanceof Error ? failure.message : String(failure)}`,
      );
  }
}
