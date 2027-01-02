// Where a new chart lies. The write and its undo are in undoWriters.spec.ts.
import { describe, expect, it } from "vitest";
import { Axis } from "../grid/axis.js";
import { SheetGeometry } from "../grid/geometry.js";
import { chartPlace } from "./chartCreate.js";

/** Columns of 80 px, rows of 20 px. */
const geo = (frozen = 0) => new SheetGeometry({ rows: new Axis(1000, 20), cols: new Axis(100, 80), frozenRows: frozen, frozenCols: 0 } as never);
const view = { width: 1100, height: 700, scrollLeft: 0, scrollTop: 0 };
const cells = { firstRow: 2, firstCol: 0, lastRow: 9, lastCol: 2 };

describe("the place of a new chart", () => {
  it("is beside the cells, at their top", () => {
    const p = chartPlace(geo(), view, cells);
    expect([p.firstRow, p.firstCol, p.lastCol]).toEqual([2, 3, 9]);
    expect(p.lastRow).toBe(16);
  });

  it("is in the middle of the view when there is no room beside them, or they are not in view", () => {
    const wide = chartPlace(geo(), view, { ...cells, lastCol: 9 });
    expect(wide.firstCol).toBeGreaterThan(1);
    expect(wide.lastCol).toBeLessThan(12);
    const far = chartPlace(geo(1), { ...view, scrollTop: 10_000 }, cells);
    expect(far.firstRow).toBeGreaterThan(500);
    expect(far.lastRow).toBeLessThan(536);
    const all = chartPlace(geo(), view, { firstRow: 0, firstCol: 0, lastRow: 1_048_575, lastCol: 16_383 });
    expect(all.lastCol).toBeLessThan(14);
  });

  it("gets smaller in a small view", () => {
    const p = chartPlace(geo(), { ...view, width: 340, height: 260 }, cells);
    expect(p.lastCol).toBeLessThan(4);
    expect(p.lastRow).toBeLessThan(13);
  });
});
