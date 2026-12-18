// The pure part of column and row resizing: the header boundary under the pointer (hidden
// columns, frozen panes), drag math, Excel's width and height conversions, the columns a resize
// applies to, column AutoFit and the layout painted before the reload.
import { describe, expect, it } from "vitest";
import { Axis } from "../grid/axis.js";
import { DEFAULT_STYLE, type CellRef } from "../grid/cellSource.js";
import { SheetGeometry, type ViewState } from "../grid/geometry.js";
import { colWidthPx, rowHeightPx, type SheetLayoutJson } from "../grid/sheetLayout.js";
import { autofitColPx, boundaryAt, colChars, dragSize, MAX_COL_PX, MAX_ROW_PX, overlayRuns, resizeTargets, rowPoints, shownText, storedColWidth, withSizes } from "./resize.js";
import { SHEET_COLS, SHEET_ROWS } from "./structureEdit.js";

const view: ViewState = { width: 600, height: 300, scrollLeft: 0, scrollTop: 0 };

/** Columns 64 px (C hidden), rows 20 px; headers 40 × 20. A: 40–104, B: 104–168, D: 168–232. */
function geo(o: { frozenCols?: number; lastRow?: number; lastCol?: number; rowRuns?: Array<{ first: number; last: number; size: number }>; colRuns?: Array<{ first: number; last: number; size: number }> } = {}) {
  return new SheetGeometry({
    rows: new Axis(100, 20, o.rowRuns ?? []),
    cols: new Axis(26, 64, o.colRuns ?? [{ first: 2, last: 2, size: 0 }]),
    headerW: 40,
    headerH: 20,
    frozenCols: o.frozenCols,
    lastRow: o.lastRow ?? 9,
    lastCol: o.lastCol ?? 5,
  });
}

describe("header boundary hit-test", () => {
  it("grabs a column's right edge within the grip on either side", () => {
    const g = geo();
    expect(boundaryAt(g, view, 103, 10)).toEqual({ axis: "col", index: 0, start: 40, size: 64 });
    expect(boundaryAt(g, view, 106, 10)).toEqual({ axis: "col", index: 0, start: 40, size: 64 });
    expect(boundaryAt(g, view, 110, 10)).toBeNull();
    expect(boundaryAt(g, view, 70, 10)).toBeNull();
    // Between the row header and column A there is nothing to resize.
    expect(boundaryAt(g, view, 41, 10)).toBeNull();
  });

  it("right of an edge with a hidden column after it grabs the hidden one (Excel's unhide drag)", () => {
    const g = geo();
    expect(boundaryAt(g, view, 166, 10)).toMatchObject({ index: 1, size: 64 });
    expect(boundaryAt(g, view, 169, 10)).toEqual({ axis: "col", index: 2, start: 168, size: 0 });
  });

  it("at a hidden boundary the divider line itself and a few pixels past it grab the hidden one", () => {
    const g = geo();
    // B's divider is painted at 167: aiming at the line grabs hidden C, as do 168–173.
    for (const x of [167, 168, 171, 173]) expect(boundaryAt(g, view, x, 10)).toEqual({ axis: "col", index: 2, start: 168, size: 0 });
    // Left of the line still sizes B; past the hidden grip nothing.
    expect(boundaryAt(g, view, 165, 10)).toMatchObject({ index: 1, size: 64 });
    expect(boundaryAt(g, view, 175, 10)).toBeNull();
    // A hidden row: the same in the row header.
    const r = geo({ rowRuns: [{ first: 2, last: 2, size: 0 }] });
    expect(boundaryAt(r, view, 10, 59)).toEqual({ axis: "row", index: 2, start: 60, size: 0 });
    expect(boundaryAt(r, view, 10, 63)).toEqual({ axis: "row", index: 2, start: 60, size: 0 });
    expect(boundaryAt(r, view, 10, 57)).toMatchObject({ index: 1, size: 20 });
  });

  it("hidden column A (row 1) is grabbed at the first header edge, only when not scrolled", () => {
    const g = geo({ colRuns: [{ first: 0, last: 1, size: 0 }] });
    expect(boundaryAt(g, view, 41, 10)).toEqual({ axis: "col", index: 1, start: 40, size: 0 });
    expect(boundaryAt(g, view, 44, 10)).toEqual({ axis: "col", index: 1, start: 40, size: 0 });
    expect(boundaryAt(g, { ...view, scrollLeft: 30 }, 41, 10)).toBeNull();
    const r = geo({ rowRuns: [{ first: 0, last: 0, size: 0 }] });
    expect(boundaryAt(r, view, 10, 21)).toEqual({ axis: "row", index: 0, start: 20, size: 0 });
  });

  it("grabs a row's bottom edge in the row header; cells and the corner never", () => {
    const g = geo();
    expect(boundaryAt(g, view, 10, 41)).toEqual({ axis: "row", index: 0, start: 20, size: 20 });
    expect(boundaryAt(g, view, 10, 59)).toEqual({ axis: "row", index: 1, start: 40, size: 20 });
    expect(boundaryAt(g, view, 10, 50)).toBeNull();
    expect(boundaryAt(g, view, 104, 41)).toBeNull(); // a cell
    expect(boundaryAt(g, view, 10, 10)).toBeNull(); // the corner
  });

  it("follows the scroll, and an edge scrolled under the frozen pane is not grabbable", () => {
    const g = geo({ frozenCols: 1 });
    const scrolled = { ...view, scrollLeft: 100 };
    // B ends at 168 − 100 = 68: under frozen A (40–104).
    expect(boundaryAt(g, scrolled, 104, 10)).toMatchObject({ index: 0 });
    // D's edge: 232 − 100 = 132.
    expect(boundaryAt(g, scrolled, 133, 10)).toMatchObject({ index: 3, start: 68, size: 64 });
    expect(boundaryAt(g, scrolled, 69, 10)).toBeNull();
  });
});

describe("drag math and Excel's units", () => {
  it("the new size is the pointer's distance from the start, clamped to Excel's range", () => {
    const b = { axis: "col" as const, index: 0, start: 40, size: 64 };
    expect(dragSize(b, 150)).toBe(110);
    expect(dragSize(b, 20)).toBe(0);
    expect(dragSize(b, 99_999)).toBe(MAX_COL_PX);
    expect(dragSize({ ...b, axis: "row" }, 99_999)).toBe(MAX_ROW_PX);
  });

  it("widths read like Excel's tooltip and paint back as the same pixels", () => {
    expect(colChars(64)).toBe(8.43);
    expect(storedColWidth(64)).toBe(9.140625);
    expect(colChars(100)).toBe(13.57);
    expect(storedColWidth(0)).toBe(0);
    for (let px = 1; px <= 800; px++) expect(colWidthPx(storedColWidth(px))).toBe(px);
  });

  it("heights are points that paint back as the same pixels", () => {
    expect(rowPoints(20)).toBe(15);
    expect(rowPoints(0)).toBe(0);
    for (let px = 1; px <= 545; px++) expect(rowHeightPx(rowPoints(px))).toBe(px);
  });
});

describe("what a resize applies to", () => {
  const R = SHEET_ROWS - 1;
  const C = SHEET_COLS - 1;
  it("every selected whole column when the dragged one is among them, else the one dragged", () => {
    const g = geo();
    const wholeBD = { firstRow: 0, lastRow: R, firstCol: 1, lastCol: 3 };
    expect(resizeTargets("col", 2, wholeBD, g)).toEqual([1, 2, 3]);
    expect(resizeTargets("col", 5, wholeBD, g)).toEqual([5]);
    expect(resizeTargets("col", 2, { ...wholeBD, lastRow: 4 }, g)).toEqual([2]);
    const wholeRows = { firstRow: 2, lastRow: 4, firstCol: 0, lastCol: C };
    expect(resizeTargets("row", 3, wholeRows, g)).toEqual([2, 3, 4]);
    expect(resizeTargets("row", 3, null, g)).toEqual([3]);
  });

  it("a range reaching the used range's end is cells: only the dragged column (row) resizes", () => {
    // Data ends at row 202 / column F: C1:D202 and A3:F5 are cells, as in Excel.
    const g = geo({ lastRow: 201, lastCol: 5 });
    expect(resizeTargets("col", 3, { firstRow: 0, lastRow: 201, firstCol: 2, lastCol: 3 }, g)).toEqual([3]);
    expect(resizeTargets("row", 3, { firstRow: 2, lastRow: 4, firstCol: 0, lastCol: 5 }, g)).toEqual([3]);
    // The same columns from their headers resize together.
    expect(resizeTargets("col", 3, { firstRow: 0, lastRow: R, firstCol: 2, lastCol: 3 }, g)).toEqual([2, 3]);
  });

  it("the whole sheet resizes every column", () => {
    const all = resizeTargets("col", 4, { firstRow: 0, lastRow: R, firstCol: 0, lastCol: C }, geo());
    expect(all.length).toBe(SHEET_COLS);
  });

  it("hidden rows (columns) at the start do not break a whole-column (row) selection", () => {
    // Row 1 hidden: a header click may select from row 2.
    const g = geo({ rowRuns: [{ first: 0, last: 0, size: 0 }] });
    expect(resizeTargets("col", 1, { firstRow: 1, lastRow: R, firstCol: 0, lastCol: 1 }, g)).toEqual([0, 1]);
    expect(resizeTargets("col", 1, { firstRow: 1, lastRow: R - 1, firstCol: 0, lastCol: 1 }, g)).toEqual([1]);
    expect(resizeTargets("col", 1, { firstRow: 2, lastRow: R, firstCol: 0, lastCol: 1 }, g)).toEqual([1]);
    // Column A hidden: a row header click may select from B.
    const c = geo({ colRuns: [{ first: 0, last: 0, size: 0 }] });
    expect(resizeTargets("row", 3, { firstRow: 2, lastRow: 4, firstCol: 1, lastCol: C }, c)).toEqual([2, 3, 4]);
  });
});

describe("column AutoFit", () => {
  const style = DEFAULT_STYLE;
  const ref = (text: string, extra: Partial<typeof style> = {}): CellRef => ({ cell: { text } as CellRef["cell"], style: { ...style, ...extra } });
  // 7 px per character, like the bundled Calibri 11 digits.
  const textWidth = (_s: unknown, t: string) => [...t].length * 7;

  it("fits the widest displayed text plus padding and gridline (Excel's W − 5 rule)", () => {
    const cells = new Map<number, CellRef>([
      [0, ref("Doanh thu")],
      [1, ref("1.200")],
      [2, ref("ngắn", { indent: 1 })],
      [3, ref("rất rất rất dài nhưng gộp ô")],
      [4, ref("xoay xoay xoay xoay xoay xoay", { rotation: 90 })],
    ]);
    const g = new SheetGeometry({ rows: new Axis(10, 20), cols: new Axis(5, 64), merges: [{ firstRow: 3, lastRow: 3, firstCol: 0, lastCol: 1 }] });
    const px = autofitColPx({ col: 0, r0: 0, r1: 9, source: { cellAt: (r) => cells.get(r) ?? null }, geo: g, showFormulas: false, textWidth });
    // "Doanh thu": 9 × 7 = 63 px + 2 × 2 padding + 1 gridline.
    expect(px).toBe(68);
    expect(colChars(px!)).toBe(9);
    expect(autofitColPx({ col: 0, r0: 0, r1: 9, source: { cellAt: () => null }, geo: g, showFormulas: false, textWidth })).toBeNull();
  });

  it("multi-line text fits its longest line; an indent adds its pixels", () => {
    const g = new SheetGeometry({ rows: new Axis(3, 20), cols: new Axis(3, 64) });
    const one = (c: CellRef) => autofitColPx({ col: 0, r0: 0, r1: 0, source: { cellAt: () => c }, geo: g, showFormulas: false, textWidth });
    expect(one(ref("ab\nabcdef\nabc"))).toBe(6 * 7 + 5);
    expect(one(ref("abc", { indent: 2 }))).toBe(3 * 7 + 5 + 18);
  });
});

describe("sizes painted before the reload", () => {
  it("lays new sizes over the runs, splitting the runs they cut", () => {
    const runs = [
      { first: 0, last: 4, size: 12, hidden: false },
      { first: 8, last: 8, size: 0, hidden: true },
    ];
    expect(
      overlayRuns(
        runs,
        new Map([
          [2, 20],
          [3, 20],
          [8, 15],
          [10, 0],
        ]),
      ),
    ).toEqual([
      { first: 0, last: 1, size: 12, hidden: false },
      { first: 2, last: 3, size: 20, hidden: false },
      { first: 4, last: 4, size: 12, hidden: false },
      { first: 8, last: 8, size: 15, hidden: false },
      { first: 10, last: 10, size: 0, hidden: true },
    ]);
  });

  it("the geometry of the new layout has the new pixels", () => {
    const l = { cols: [], rows: [], defaultColWidth: 9.140625, defaultColWidthPx: 64, defaultRowHeight: 15, rowsHiddenByDefault: false, lastRow: 5, lastCol: 5, merges: [], frozen: null, showGridLines: true } as unknown as SheetLayoutJson;
    const g = SheetGeometry.fromLayout(withSizes(l, new Map([[1, storedColWidth(110)]]), new Map([[2, rowPoints(33)]])));
    expect(g.cols.size(1)).toBe(110);
    expect(g.cols.size(0)).toBe(64);
    expect(g.rows.size(2)).toBe(33);
  });

  it("keeps the layout's other fields and leaves runs alone without sizes", () => {
    const runs = [{ first: 1, last: 3, size: 20, hidden: false }];
    expect(overlayRuns(runs, new Map())).toBe(runs);
    const l = { cols: runs, rows: [], extra: 1 };
    const out = withSizes(l, new Map(), new Map([[0, 0]]));
    expect(out.extra).toBe(1);
    expect(out.cols).toBe(runs);
    expect(out.rows).toEqual([{ first: 0, last: 0, size: 0, hidden: true }]);
  });
});

describe("formula view and narrow widths", () => {
  const ref = (text: string, formula: string | null): CellRef => ({ cell: { text, formula } as CellRef["cell"], style: DEFAULT_STYLE });
  const textWidth = (_s: unknown, t: string) => [...t].length * 7;

  it("formula view measures the formula with its `=`", () => {
    expect(shownText(ref("3", "A1+B1"), true)).toBe("=A1+B1");
    expect(shownText(ref("3", "A1+B1"), false)).toBe("3");
    expect(shownText(ref("x", null), true)).toBe("x");
    const g = new SheetGeometry({ rows: new Axis(3, 20), cols: new Axis(3, 64) });
    const c = ref("3", "A1+B1");
    const fit = (showFormulas: boolean) => autofitColPx({ col: 0, r0: 0, r1: 0, source: { cellAt: () => c }, geo: g, showFormulas, textWidth });
    expect(fit(false)).toBe(7 + 5);
    expect(fit(true)).toBe(6 * 7 + 5);
  });

  it("columns narrower than a digit plus padding scale by MDW + 5; AutoFit stops at Excel's widest", () => {
    expect(colChars(6)).toBe(0.5);
    expect(storedColWidth(6)).toBe(Math.trunc((6 / 7) * 256) / 256);
    expect(colWidthPx(storedColWidth(6))).toBe(6);
    // Another maximum digit width (a wider Normal font).
    expect(colChars(72, 8)).toBe(8.38);
    const g = new SheetGeometry({ rows: new Axis(1, 20), cols: new Axis(1, 64) });
    const wide: CellRef = { cell: { text: "x".repeat(1000) } as CellRef["cell"], style: DEFAULT_STYLE };
    expect(autofitColPx({ col: 0, r0: 0, r1: 0, source: { cellAt: () => wide }, geo: g, showFormulas: false, textWidth })).toBe(MAX_COL_PX);
  });

  it("a drag never goes below 0 rows or past Excel's tallest row", () => {
    const b = { axis: "row" as const, index: 0, start: 20, size: 20 };
    expect(dragSize(b, 20.4)).toBe(0);
    expect(dragSize(b, 55.6)).toBe(36);
    expect(rowHeightPx(409)).toBe(MAX_ROW_PX);
  });
});
