// Run-aware visibility steps of Axis (X5 P4): same answers as a scan, without the scan.
import { describe, expect, it } from "vitest";
import { Axis, type PxRun } from "./axis.js";

/** The scans `Axis` used before: one index at a time. */
const scan = {
  next(a: Axis, i: number): number {
    for (let j = Math.max(0, i); j < a.count; j++) if (a.size(j) > 0) return j;
    return scan.prev(a, Math.min(i, a.count - 1));
  },
  prev(a: Axis, i: number): number {
    for (let j = Math.min(i, a.count - 1); j >= 0; j--) if (a.size(j) > 0) return j;
    return 0;
  },
  step(a: Axis, i: number, steps: number): number {
    let j = i;
    const dir = Math.sign(steps);
    for (let n = Math.abs(steps); n > 0; n--) {
      let k = j + dir;
      while (k >= 0 && k < a.count && a.size(k) <= 0) k += dir;
      if (k < 0 || k >= a.count) break;
      j = k;
    }
    return j;
  },
};

/** A small deterministic PRNG. */
function rng(seed: number) {
  let s = seed >>> 0;
  return (n: number) => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s % n;
  };
}

describe("Axis visibility (X5 P4)", () => {
  it("matches the index-by-index scan on random runs, overlapping and hidden-by-default ones included", () => {
    for (let seed = 1; seed <= 60; seed++) {
      const r = rng(seed);
      const count = 1 + r(120);
      const runs: PxRun[] = [];
      for (let k = r(12); k > 0; k--) {
        const first = r(count + 5);
        runs.push({ first, last: first + r(20), size: r(3) === 0 ? 20 + r(5) : 0 });
      }
      const a = new Axis(count, seed % 4 === 0 ? 0 : 20, runs);
      for (let i = -3; i < count + 3; i++) {
        expect(a.nextVisible(i), `seed ${seed} next ${i}`).toBe(scan.next(a, i));
        expect(a.prevVisible(i), `seed ${seed} prev ${i}`).toBe(scan.prev(a, i));
        for (const s of [1, -1, 3, -4, 50]) expect(a.step(i, s), `seed ${seed} step ${i} ${s}`).toBe(scan.step(a, i, s));
      }
    }
  });

  it("skips a hidden run of a million rows at once", () => {
    const a = new Axis(1_048_576, 20, [{ first: 10, last: 1_040_000, size: 0 }]);
    const t0 = performance.now();
    for (let k = 0; k < 10_000; k++) {
      a.nextVisible(10);
      a.prevVisible(1_040_000);
      a.step(9, 1);
      a.step(1_040_001, -1);
    }
    const ms = performance.now() - t0;
    expect(a.nextVisible(10)).toBe(1_040_001);
    expect(a.prevVisible(1_040_000)).toBe(9);
    expect(a.step(9, 1)).toBe(1_040_001);
    expect(a.step(1_040_001, -1)).toBe(9);
    expect(a.indexAt(a.offset(10))).toBe(1_040_001);
    // 40,000 calls; a scan would walk 4 × 10^10 indexes.
    expect(ms).toBeLessThan(500);
  });

  it("an axis hidden by default shows only its runs", () => {
    const a = new Axis(1_000_000, 0, [{ first: 500_000, last: 500_001, size: 15 }]);
    expect(a.nextVisible(0)).toBe(500_000);
    expect(a.nextVisible(500_002)).toBe(500_001);
    expect(a.prevVisible(999_999)).toBe(500_001);
    expect(a.prevVisible(10)).toBe(0);
  });
});
