// Specs run against the package's own modules (`.js` imports; no formula view, tile client, charts or host-computed marks).
import { describe, expect, it, vi } from "vitest";
import { Axis } from "./axis.js";
import { defaultColPx, SheetGeometry } from "./geometry.js";
import type { SheetLayoutJson } from "./sheetLayout.js";

describe("axis prefix sums", () => {
  const axis = new Axis(1_048_576, 20, [
    { first: 2, last: 3, size: 40 },
    { first: 5, last: 5, size: 0 },
    { first: 1_000_000, last: 1_000_009, size: 30 },
  ]);

  it("offsets, sizes and the total from sparse runs", () => {
    expect(axis.offset(0)).toBe(0);
    expect(axis.offset(2)).toBe(40);
    expect(axis.offset(3)).toBe(80);
    expect(axis.offset(4)).toBe(120);
    expect(axis.offset(6)).toBe(140); // row 5 hidden
    expect(axis.size(5)).toBe(0);
    expect(axis.hidden(5)).toBe(true);
    expect(axis.offset(1_000_010) - axis.offset(1_000_000)).toBe(300);
    expect(axis.total).toBe(1_048_576 * 20 + 2 * 20 - 20 + 10 * 10);
  });

  it("indexAt finds the visible index under a pixel, skipping hidden ones", () => {
    expect(axis.indexAt(0)).toBe(0);
    expect(axis.indexAt(39)).toBe(1);
    expect(axis.indexAt(40)).toBe(2);
    expect(axis.indexAt(119)).toBe(3);
    expect(axis.indexAt(120)).toBe(4);
    expect(axis.indexAt(140)).toBe(6);
    expect(axis.indexAt(-5)).toBe(0);
    expect(axis.indexAt(1e12)).toBe(1_048_575);
    for (const i of [0, 7, 999_999, 1_000_005, 1_048_575]) expect(axis.indexAt(axis.offset(i))).toBe(i);
  });

  it("step skips hidden indexes and stops at the ends", () => {
    expect(axis.step(4, 1)).toBe(6);
    expect(axis.step(6, -1)).toBe(4);
    expect(axis.step(0, -3)).toBe(0);
    expect(axis.step(1_048_574, 5)).toBe(1_048_575);
    expect(axis.step(0, 10)).toBe(11);
  });
});

const layout = (over: Partial<SheetLayoutJson> = {}): SheetLayoutJson => ({
  lastRow: 99_999,
  lastCol: 49,
  defaultRowHeight: 15,
  defaultColWidth: 9.140625,
  defaultColWidthPx: 64,
  rowsHiddenByDefault: false,
  rows: [],
  cols: [],
  frozen: null,
  showGridLines: true,
  merges: [],
  ...over,
});

describe("sheet geometry", () => {
  it("sizes the whole sheet from the layout, with padding past the content", () => {
    const g = SheetGeometry.fromLayout(layout({ rows: [{ first: 0, last: 0, size: 30, hidden: false }], cols: [{ first: 1, last: 1, size: 20, hidden: false }, { first: 2, last: 2, size: 5, hidden: true }] }));
    expect(g.rows.count).toBe(100_000 + 30);
    expect(g.cols.count).toBe(58);
    expect(g.rows.size(0)).toBe(40);
    expect(g.rows.size(1)).toBe(20);
    expect(defaultColPx({ defaultColWidth: 9.140625 })).toBe(64);
    expect(defaultColPx({ defaultColWidth: 8.43, defaultColWidthPx: 80 })).toBe(80);
    expect(g.cols.size(0)).toBe(64);
    expect(g.cols.size(1)).toBe(140);
    expect(g.cols.size(2)).toBe(0);
    expect(g.contentHeight).toBe(g.headerH + 40 + 100_029 * 20);
    // The crate's pixel value wins over converting the stored width.
    expect(SheetGeometry.fromLayout(layout({ defaultColWidth: 11.42578125, defaultColWidthPx: 80 })).cols.size(0)).toBe(80);
    const empty = SheetGeometry.fromLayout(layout({ lastRow: null, lastCol: null }));
    expect([empty.rows.count, empty.cols.count]).toEqual([100, 26]);
  });

  it("regions and hit-testing keep frozen panes in place", () => {
    const g = SheetGeometry.fromLayout(layout({ frozen: { rows: 2, cols: 1, topLeft: [2, 1] }, merges: [{ firstRow: 10, firstCol: 3, lastRow: 12, lastCol: 5 }] }));
    const v = { width: 600, height: 400, scrollLeft: 640, scrollTop: 2000 };
    const regs = g.regions(v);
    expect(regs.map((r) => r.key)).toEqual(["main", "top", "left", "corner"]);
    const main = regs[0];
    expect(main.r0).toBe(2 + 100); // 2,000 px past the frozen rows
    expect(main.c0).toBe(1 + 10);
    const H = g.headerH;
    const W = g.headerW;
    // Inside the frozen top rows the column scrolls but the row does not.
    expect(g.hit(W + 64 + 5, H + 5, v)).toEqual({ area: "cell", row: 0, col: 11 });
    // Frozen first column.
    expect(g.hit(W + 5, H + 40 + 5, v)).toEqual({ area: "cell", row: 102, col: 0 });
    expect(g.hit(W + 64 + 5, H + 40 + 5, v)).toEqual({ area: "cell", row: 102, col: 11 });
    expect(g.hit(5, H + 5, v)).toEqual({ area: "rowHeader", row: 0 });
    expect(g.hit(W + 5, 5, v)).toEqual({ area: "colHeader", col: 0 });
    expect(g.hit(2, 2, v)).toEqual({ area: "corner" });
    // A point in a merge hits its top-left cell.
    const at = { width: 600, height: 400, scrollLeft: 0, scrollTop: 0 };
    const y = H + g.rows.offset(11) + 3;
    const x = W + g.cols.offset(4) + 3;
    expect(g.hit(x, y, at)).toEqual({ area: "cell", row: 10, col: 3 });
  });

  it("boxes split across panes, grow over merges and clip to the view", () => {
    const g = SheetGeometry.fromLayout(layout({ frozen: { rows: 1, cols: 0, topLeft: [1, 0] }, merges: [{ firstRow: 4, firstCol: 1, lastRow: 6, lastCol: 2 }] }));
    const v = { width: 800, height: 400, scrollLeft: 0, scrollTop: 0 };
    const boxes = g.boxes({ firstRow: 0, firstCol: 0, lastRow: 2, lastCol: 1 }, v);
    expect(boxes).toHaveLength(2); // frozen row 1 + rows 2–3
    expect(boxes[0]).toEqual({ left: g.headerW, top: g.headerH + 20, width: 128, height: 40 });
    expect(boxes[1]).toEqual({ left: g.headerW, top: g.headerH, width: 128, height: 20 });
    const merged = g.boxes({ firstRow: 5, firstCol: 2, lastRow: 5, lastCol: 2 }, v);
    expect(merged).toEqual([{ left: g.headerW + 64, top: g.headerH + 80, width: 128, height: 60 }]);
    // Scrolled under the frozen row: nothing in the scrolling pane.
    expect(g.boxes({ firstRow: 2, firstCol: 0, lastRow: 2, lastCol: 0 }, { ...v, scrollTop: 400 })).toEqual([]);
  });

  it("reveal scrolls as little as needed, never under the frozen panes", () => {
    const g = SheetGeometry.fromLayout(layout({ frozen: { rows: 1, cols: 1, topLeft: [1, 1] } }));
    const v = { width: 500, height: 300, scrollLeft: 0, scrollTop: 0 };
    expect(g.reveal(3, 2, v)).toEqual({ scrollLeft: 0, scrollTop: 0 });
    const down = g.reveal(500, 2, v);
    expect(g.rows.offset(501) - down.scrollTop).toBe(300 - g.headerH);
    const back = g.reveal(5, 2, { ...v, scrollTop: 5000 });
    expect(back.scrollTop).toBe(g.rows.offset(5) - g.frozenH);
    const right = g.reveal(3, 40, v);
    expect(g.cols.offset(41) - right.scrollLeft).toBe(500 - g.headerW);
    expect(g.reveal(0, 0, { ...v, scrollTop: 900, scrollLeft: 900 })).toEqual({ scrollLeft: 900, scrollTop: 900 });
  });
});

describe("merges in a range", () => {
  const merges = [{ firstRow: 2, firstCol: 1, lastRow: 3, lastCol: 3 }, { firstRow: 700, firstCol: 0, lastRow: 1400, lastCol: 0 }];

  it("finds them wherever the range starts and ends", () => {
    const g = SheetGeometry.fromLayout(layout({ merges }));
    expect(g.mergesIn(0, 1_048_575, 0, 16_383)).toEqual(merges);
    expect(g.mergesIn(0, 3, 0, 5)).toEqual([merges[0]]);
    expect(g.mergesIn(1400, 1400, 0, 0)).toEqual([merges[1]]);
    expect(g.mergesIn(1401, 1_048_575, 0, 5)).toEqual([]);
    expect(SheetGeometry.fromLayout(layout()).mergesIn(0, 1_048_575, 0, 5)).toEqual([]);
  });

  it("a whole-column range reads no bucket past the last merge", () => {
    const g = SheetGeometry.fromLayout(layout({ merges }));
    const get = vi.spyOn(Map.prototype, "get");
    g.mergesIn(0, 1_048_575, 0, 5);
    const reads = get.mock.calls.length;
    get.mockRestore();
    expect(reads).toBeLessThan(100);
  });
});
