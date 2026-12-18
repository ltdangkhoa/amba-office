// Autoscroll math while dragging past the grid's edge: the speed curve, the step per axis, the
// edges below the headers and frozen panes, and the clamp at the content's ends.
import { describe, expect, it } from "vitest";
import { Axis } from "../grid/axis.js";
import { SheetGeometry } from "../grid/geometry.js";
import { AUTOSCROLL_MAX_PX, AUTOSCROLL_MIN_PX, autoScrollSpeed, autoScrollStep, clampScroll, scrollEdges } from "./autoScroll.js";

describe("autoscroll", () => {
  it("the speed is 0 inside, creeps right past the edge and grows faster than the distance up to a cap", () => {
    expect(autoScrollSpeed(0)).toBe(0);
    expect(autoScrollSpeed(-5)).toBe(0);
    expect(autoScrollSpeed(Number.NaN)).toBe(0);
    expect(autoScrollSpeed(1)).toBe(AUTOSCROLL_MIN_PX + 1);
    const speeds = [1, 10, 20, 40, 80].map(autoScrollSpeed);
    for (let i = 1; i < speeds.length; i++) expect(speeds[i]).toBeGreaterThan(speeds[i - 1]);
    // Doubling the distance more than doubles the extra speed.
    expect(autoScrollSpeed(40) - AUTOSCROLL_MIN_PX).toBeGreaterThan(2 * (autoScrollSpeed(20) - AUTOSCROLL_MIN_PX));
    expect(autoScrollSpeed(10_000)).toBe(AUTOSCROLL_MAX_PX);
  });

  it("the step scrolls each axis toward the edge the pointer is past", () => {
    const e = { left: 40, top: 20, right: 600, bottom: 300 };
    expect(autoScrollStep(300, 150, e)).toEqual({ dx: 0, dy: 0 });
    expect(autoScrollStep(40, 20, e)).toEqual({ dx: 0, dy: 0 }); // on the edge: inside
    expect(autoScrollStep(610, 150, e)).toEqual({ dx: autoScrollSpeed(10), dy: 0 });
    expect(autoScrollStep(300, 340, e)).toEqual({ dx: 0, dy: autoScrollSpeed(40) });
    expect(autoScrollStep(10, 5, e)).toEqual({ dx: -autoScrollSpeed(30), dy: -autoScrollSpeed(15) });
    expect(autoScrollStep(700, -100, e)).toEqual({ dx: autoScrollSpeed(100), dy: -autoScrollSpeed(120) });
  });

  it("the edges sit below the header and the frozen rows, right of the row header and the frozen columns", () => {
    const geo = new SheetGeometry({ rows: new Axis(100, 20), cols: new Axis(30, 64), headerW: 40, headerH: 20 });
    expect(scrollEdges(geo, { width: 600, height: 300 })).toEqual({ left: 40, top: 20, right: 600, bottom: 300 });
    const frozen = new SheetGeometry({ rows: new Axis(100, 20), cols: new Axis(30, 64), headerW: 40, headerH: 20, frozenRows: 2, frozenCols: 1 });
    expect(scrollEdges(frozen, { width: 600, height: 300 })).toEqual({ left: 104, top: 60, right: 600, bottom: 300 });
    // A pointer over the frozen rows scrolls back up.
    expect(autoScrollStep(300, 50, scrollEdges(frozen, { width: 600, height: 300 })).dy).toBeLessThan(0);
    // Pixel sizes win over the counts (a plain object with only the counts works too).
    const plain = { headerW: 40, headerH: 20, frozenRows: 1, frozenCols: 1, rows: { offset: (i: number) => i * 20 }, cols: { offset: (i: number) => i * 64 } };
    expect(scrollEdges(plain, { width: 600, height: 300 })).toEqual({ left: 104, top: 40, right: 600, bottom: 300 });
    expect(scrollEdges({ ...plain, frozenW: 10, frozenH: 5 }, { width: 600, height: 300 })).toEqual({ left: 50, top: 25, right: 600, bottom: 300 });
    // A view smaller than the frozen part keeps a non-negative area.
    expect(scrollEdges(frozen, { width: 50, height: 30 })).toEqual({ left: 104, top: 60, right: 104, bottom: 60 });
  });

  it("the clamp stops at the content's ends", () => {
    expect(clampScroll({ dx: -50, dy: 50 }, { scrollLeft: 20, scrollTop: 0 }, 1000, 1000)).toEqual({ dx: -20, dy: 50 });
    expect(clampScroll({ dx: 50, dy: 50 }, { scrollLeft: 990, scrollTop: 1000 }, 1000, 1000)).toEqual({ dx: 10, dy: 0 });
    expect(clampScroll({ dx: 0, dy: -10 }, { scrollLeft: 0, scrollTop: 0 }, 0, 0)).toEqual({ dx: 0, dy: 0 });
  });
});
