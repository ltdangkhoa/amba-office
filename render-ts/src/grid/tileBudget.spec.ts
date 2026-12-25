import { describe, expect, it } from "vitest";
import { TileMotion, estimateTileBytes, prefetchPlan, warmOrder } from "./tileBudget.js";
import type { Tile } from "./tileCodec.js";

const limit = { maxTr: 99, maxTc: 9 };
const box = { r0: 5, r1: 5, c0: 0, c1: 0 };

describe("prefetchPlan", () => {
  it("at rest is the one-tile ring: above, below, then right (none left of column 0)", () => {
    expect(prefetchPlan([box], { rows: 0, cols: 0 }, limit)).toEqual([
      [4, 0],
      [6, 0],
      [5, 1],
    ]);
  });

  it("looks ahead in the direction of motion, more tiles the faster it goes, capped", () => {
    const slow = prefetchPlan([box], { rows: 1, cols: 0 }, limit);
    expect(slow.slice(0, 1)).toEqual([[6, 0]]);
    const fast = prefetchPlan([box], { rows: 5, cols: 0 }, limit);
    expect(fast.slice(0, 3)).toEqual([
      [6, 0],
      [7, 0],
      [8, 0],
    ]);
    const up = prefetchPlan([box], { rows: -100, cols: 0 }, limit);
    expect(up.slice(0, 4)).toEqual([
      [4, 0],
      [3, 0],
      [2, 0],
      [1, 0],
    ]);
    expect(up).toContainEqual([6, 0]); // the ring behind still comes
  });

  it("stays inside the sheet's limits, skips visible tiles and obeys the budget cap", () => {
    const edge = prefetchPlan([{ r0: 99, r1: 99, c0: 9, c1: 9 }], { rows: 10, cols: 10 }, limit);
    expect(edge).toEqual([
      [98, 9],
      [99, 8],
    ]);
    const two = prefetchPlan([box, { r0: 6, r1: 6, c0: 0, c1: 0 }], { rows: 0, cols: 0 }, limit);
    expect(two).not.toContainEqual([6, 0]);
    expect(prefetchPlan([box], { rows: 10, cols: 0 }, limit, 2)).toHaveLength(2);
  });
});

describe("TileMotion", () => {
  it("measures tiles per second and rests after a pause", () => {
    const m = new TileMotion();
    expect(m.update(0, 0, 0, 200, 30)).toEqual({ rows: 0, cols: 0 });
    const v = m.update(100, 200, 0, 200, 30); // one tile in 0.1 s → 10 tiles/s, smoothed
    expect(v.rows).toBeCloseTo(5);
    expect(m.update(100 + TileMotion.RESET_MS + 1, 400, 0, 200, 30)).toEqual({ rows: 0, cols: 0 });
    m.update(400, 600, 0, 200, 30);
    expect(m.update(420, 600 + 200 * (TileMotion.JUMP_TILES + 1), 0, 200, 30)).toEqual({ rows: 0, cols: 0 });
  });
});

describe("estimateTileBytes / warmOrder", () => {
  it("grows with cells and text", () => {
    const base = { rowCount: 200, colCount: 30, styles: [], merges: [], cells: [] } as unknown as Tile;
    const cell = (text: string) => ({ row: 0, col: 0, flags: 0, style: 0, value: { kind: "text", value: text }, text, formula: null, color: null, align: "left", fill: null });
    const one = { ...base, cells: [cell("ab")] } as unknown as Tile;
    const long = { ...base, cells: [cell("a".repeat(100))] } as unknown as Tile;
    expect(estimateTileBytes(one)).toBeGreaterThan(estimateTileBytes(base));
    expect(estimateTileBytes(long)).toBeGreaterThan(estimateTileBytes(one));
  });

  it("orders the warm-up nearest the viewport first, rows before columns", () => {
    const o = warmOrder(3, 1, { tr: 1, tc: 0 });
    expect(o[0]).toEqual([1, 0]);
    expect(o.slice(1, 3)).toEqual([
      [0, 0],
      [2, 0],
    ]);
    expect(o).toHaveLength(8);
  });
});
