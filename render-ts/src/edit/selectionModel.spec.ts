// The headless selection: ⌘-click ranges, ⇧-extend, and every navigation key, driven the way a
// host runs `selectionKeyAction` (move, select, select a rectangle, data edge).
import { describe, expect, it } from "vitest";
import { Axis } from "../grid/axis.js";
import { SheetGeometry, type CellRect } from "../grid/geometry.js";
import {
  addRect,
  clampToUsed,
  currentRegion,
  dataEdge,
  EDGE_SCAN_LIMIT,
  initialSelection,
  moveSelection,
  rangesHave,
  selectCell,
  selectionIsRange,
  selectionKeyAction,
  selectionRange,
  selectionRanges,
  selectAll,
  selectAllRect,
  selectAxis,
  selectAxisRect,
  selectKeepingActive,
  selectRect,
  selectSheet,
  SHEET_RECT,
  tableDataRect,
  tableSelectAllRect,
  toggleCell,
  withoutCell,
  withoutRect,
  type GridCell,
  type SelectionGeometry,
  type SelectionKey,
  type SelectionState,
} from "./selectionModel.js";
import { rangesA1 } from "./selectionText.js";
import { SHEET_COLS, SHEET_ROWS, wholeOf } from "./structureEdit.js";
import type { SheetTable } from "../grid/sheetLayout.js";

const rect = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol): CellRect => ({ firstRow, firstCol, lastRow, lastCol });
const size = (rs: readonly CellRect[]) => rs.reduce((n, r) => n + (r.lastRow - r.firstRow + 1) * (r.lastCol - r.firstCol + 1), 0);

/** A host's driver over the model: one state, keys run as a host runs their actions. */
function driver(geo: SelectionGeometry | null, o: { values?: (row: number, col: number) => boolean; pageRows?: number } = {}) {
  let s: SelectionState = initialSelection();
  const revealed: GridCell[] = [];
  let pageReads = 0;
  let cellReads = 0;
  const hasValue = async (row: number, col: number) => {
    cellReads++;
    return o.values?.(row, col) ?? false;
  };
  const reveal = () => revealed.push(s.active);
  return {
    get state() {
      return s;
    },
    get active() {
      return s.active;
    },
    get range() {
      return selectionRange(geo, s);
    },
    get ranges() {
      return selectionRanges(geo, s);
    },
    get isRange() {
      return selectionIsRange(geo, s);
    },
    revealed,
    reads: () => ({ pageReads, cellReads }),
    select(row: number, col: number, extend = false) {
      s = selectCell(geo, s, row, col, extend);
      reveal();
    },
    selectRect(r: CellRect, keep = false) {
      s = selectRect(geo, s, r, keep);
    },
    addRect(r: CellRect) {
      s = addRect(geo, s, r);
    },
    toggleCell(row: number, col: number) {
      s = toggleCell(geo, s, row, col);
    },
    corner() {
      s = selectSheet(geo, s);
    },
    async key(key: string, mods: Omit<SelectionKey, "key"> = {}): Promise<boolean> {
      const pageRows = () => {
        pageReads++;
        return o.pageRows ?? 10;
      };
      const a = selectionKeyAction({ key, ...mods }, geo, s, pageRows);
      if (!a) return false;
      switch (a.kind) {
        case "move":
          s = moveSelection(geo, s, a.dr, a.dc, a.extend, a.n);
          reveal();
          break;
        case "select":
          s = selectCell(geo, s, a.row, a.col, a.extend);
          reveal();
          break;
        case "selectRect":
          s = selectRect(geo, s, a.rect);
          break;
        case "selectAll":
          s = await selectAll(geo, s, (row, col) => {
            cellReads++;
            return o.values?.(row, col) ?? false;
          });
          break;
        case "edge": {
          const to = await dataEdge(geo, s, a.dr, a.dc, hasValue);
          s = selectCell(geo, s, to.row, to.col, a.extend);
          reveal();
          break;
        }
      }
      return true;
    },
  };
}

/** 100 rows × 20 columns, row 4 (index 3) and column C (index 2) hidden, E6:F7 merged, data up to J50. */
const sheet = (o: { rows?: number; hiddenRow?: number | null; lastRow?: number } = {}) =>
  new SheetGeometry({
    rows: new Axis(o.rows ?? 100, 20, o.hiddenRow === null ? [] : [{ first: o.hiddenRow ?? 3, last: o.hiddenRow ?? 3, size: 0 }]),
    cols: new Axis(20, 64, [{ first: 2, last: 2, size: 0 }]),
    merges: [rect(5, 4, 6, 5)],
    lastRow: o.lastRow ?? 49,
    lastCol: 9,
  });

describe("multi-range selection", () => {
  it("takes one cell out of a rectangle as at most four rectangles", () => {
    const left = withoutCell(rect(0, 0, 2, 2), 1, 1);
    expect(left).toEqual([rect(0, 0, 0, 2), rect(2, 0, 2, 2), rect(1, 0), rect(1, 2)]);
    expect(size(left)).toBe(8);
    expect(rangesHave(left, 1, 1)).toBe(false);
    expect(withoutCell(rect(0, 0), 0, 0)).toEqual([]);
    expect(withoutCell(rect(0, 0), 5, 5)).toEqual([rect(0, 0)]);
    expect(size(withoutRect(rect(0, 0, 3, 3), rect(1, 1, 2, 2)))).toBe(12);
  });

  it("adds ranges with ⌘-click, keeps them on ⇧ and drops them on a plain click", () => {
    const sel = driver(null);
    sel.select(0, 0);
    sel.toggleCell(2, 3);
    sel.toggleCell(4, 1);
    sel.select(6, 2, true); // ⇧ extends the last range
    expect(sel.ranges).toEqual([rect(0, 0), rect(2, 3), rect(4, 1, 6, 2)]);
    expect(sel.isRange).toBe(true);
    expect(sel.active).toEqual({ row: 6, col: 2 });
    sel.select(9, 9);
    expect(sel.ranges).toEqual([rect(9, 9)]);
    expect(sel.isRange).toBe(false);
  });

  it("takes a selected cell out on ⌘-click, but never the only one", () => {
    const sel = driver(null);
    sel.select(0, 0);
    const before = sel.state;
    sel.toggleCell(0, 0);
    expect(sel.state).toBe(before);
    expect(sel.ranges).toEqual([rect(0, 0)]);
    sel.toggleCell(3, 3);
    sel.toggleCell(0, 0);
    expect(sel.ranges).toEqual([rect(3, 3)]);
    sel.selectRect(rect(0, 0, 0, 2));
    sel.toggleCell(0, 1);
    expect(sel.ranges).toEqual([rect(0, 0), rect(0, 2)]);
    expect(sel.active).toEqual({ row: 0, col: 2 });
  });

  it("adds a header's rows or columns beside the other ranges", () => {
    const sel = driver(null);
    sel.selectRect(rect(0, 0, 1, 1));
    sel.addRect(rect(0, 4, 99, 4));
    sel.selectRect(rect(0, 4, 99, 5), true); // a ⌘-drag over the headers
    expect(sel.ranges).toEqual([rect(0, 0, 1, 1), rect(0, 4, 99, 5)]);
    expect(rangesA1(sel.ranges)).toBe("A1:B2,E1:F100");
  });

  it("⌘-click on a merge takes the whole merge out, and adds it as one cell", () => {
    const sel = driver(sheet());
    sel.selectRect(rect(4, 3, 7, 6));
    sel.toggleCell(6, 5); // inside E6:F7
    expect(size(sel.ranges)).toBe(16 - 4);
    for (const [r, c] of [[5, 4], [5, 5], [6, 4], [6, 5]]) expect(rangesHave(sel.ranges, r, c)).toBe(false);
    sel.select(0, 0);
    sel.toggleCell(6, 5);
    expect(sel.active).toEqual({ row: 5, col: 4 });
    expect(sel.ranges).toEqual([rect(0, 0), rect(5, 4, 6, 5)]);
  });

  it("keeps the fields a change leaves alone (identity), so a host store skips them", () => {
    const geo = sheet();
    const s0 = selectRect(geo, initialSelection(), rect(0, 0, 1, 1));
    const s1 = selectCell(geo, s0, 4, 4, true);
    expect(s1.anchor).toBe(s0.anchor);
    expect(s1.extra).toBe(s0.extra);
    const s2 = selectCell(geo, s1, 8, 8);
    expect(s2.anchor).toBe(s2.active);
    expect(s2.extra).toBe(s1.extra); // already empty: not replaced
  });
});

describe("selection state", () => {
  it("clamps into the sheet, onto visible rows and columns, and snaps a merge to its top-left", () => {
    const sel = driver(sheet());
    sel.select(500, 500);
    expect(sel.active).toEqual({ row: 99, col: 19 });
    sel.select(3, 2); // hidden row and column: the next visible ones
    expect(sel.active).toEqual({ row: 4, col: 3 });
    sel.select(6, 5);
    expect(sel.active).toEqual({ row: 5, col: 4 });
    expect(sel.range).toEqual(rect(5, 4, 6, 5));
    expect(sel.isRange).toBe(false); // one merge is one cell
    expect(sel.revealed).toEqual([{ row: 99, col: 19 }, { row: 4, col: 3 }, { row: 5, col: 4 }]);
  });

  it("without geometry nothing is clamped, snapped or moved, and keys are not handled", async () => {
    const sel = driver(null);
    sel.select(-1, 3);
    expect(sel.active).toEqual({ row: -1, col: 3 });
    expect(moveSelection(null, sel.state, 1, 0).active).toEqual({ row: -1, col: 3 });
    expect(await sel.key("ArrowDown")).toBe(false);
    expect(await dataEdge(null, sel.state, 1, 0, async () => true)).toBe(sel.state.active);
  });
});

describe("selection keys", () => {
  it("arrows skip hidden rows and columns and stop at the sheet's edge", async () => {
    const sel = driver(sheet());
    sel.select(2, 1);
    await sel.key("ArrowDown");
    expect(sel.active).toEqual({ row: 4, col: 1 });
    await sel.key("ArrowRight");
    expect(sel.active).toEqual({ row: 4, col: 3 });
    await sel.key("ArrowUp");
    await sel.key("ArrowLeft");
    expect(sel.active).toEqual({ row: 2, col: 1 });
    sel.select(0, 0);
    await sel.key("ArrowUp");
    await sel.key("ArrowLeft");
    expect(sel.active).toEqual({ row: 0, col: 0 });
    sel.select(99, 19);
    await sel.key("ArrowDown");
    await sel.key("ArrowRight");
    expect(sel.active).toEqual({ row: 99, col: 19 });
  });

  it("arrows treat a merge as one cell, entering at its top-left and leaving by its far edge", async () => {
    const sel = driver(sheet());
    sel.select(5, 3);
    await sel.key("ArrowRight");
    expect(sel.active).toEqual({ row: 5, col: 4 });
    await sel.key("ArrowRight");
    expect(sel.active).toEqual({ row: 5, col: 6 });
    sel.select(6, 6);
    await sel.key("ArrowLeft");
    expect(sel.active).toEqual({ row: 5, col: 4 });
    await sel.key("ArrowDown");
    expect(sel.active).toEqual({ row: 7, col: 4 });
  });

  it("⇧+arrow extends from the anchor, the range grown over merges", async () => {
    const sel = driver(sheet());
    sel.select(4, 4);
    await sel.key("ArrowDown", { shiftKey: true });
    expect(sel.active).toEqual({ row: 5, col: 4 });
    expect(sel.state.anchor).toEqual({ row: 4, col: 4 });
    expect(sel.range).toEqual(rect(4, 4, 6, 5));
    expect(sel.isRange).toBe(true);
    await sel.key("ArrowRight", { shiftKey: true }); // leaves the merge by its far column
    expect(sel.active).toEqual({ row: 5, col: 6 });
    expect(sel.range).toEqual(rect(4, 4, 6, 6));
    await sel.key("ArrowDown"); // a plain arrow collapses
    expect(sel.isRange).toBe(false);
  });

  it("Ctrl/Cmd+arrow goes to the data edge: end of a block, next value over a gap, end of the sheet", async () => {
    // Column A: rows 1–5 (row 4 hidden), 11–13; nothing else.
    const values = (row: number, col: number) => col === 0 && ((row >= 0 && row <= 4) || (row >= 10 && row <= 12));
    const sel = driver(sheet({ lastRow: 12 }), { values });
    await sel.key("ArrowDown", { ctrlKey: true });
    expect(sel.active).toEqual({ row: 4, col: 0 });
    await sel.key("ArrowDown", { metaKey: true });
    expect(sel.active).toEqual({ row: 10, col: 0 });
    await sel.key("ArrowDown", { ctrlKey: true });
    expect(sel.active).toEqual({ row: 12, col: 0 });
    await sel.key("ArrowDown", { ctrlKey: true }); // past the data: the sheet's last row
    expect(sel.active).toEqual({ row: 99, col: 0 });
    await sel.key("ArrowUp", { ctrlKey: true });
    expect(sel.active).toEqual({ row: 12, col: 0 });
    await sel.key("ArrowUp", { ctrlKey: true, shiftKey: true }); // ⇧ extends
    expect(sel.active).toEqual({ row: 10, col: 0 });
    expect(sel.range).toEqual(rect(10, 0, 12, 0));
    sel.select(0, 0);
    await sel.key("ArrowUp", { ctrlKey: true }); // already at the edge
    expect(sel.active).toEqual({ row: 0, col: 0 });
    sel.select(0, 5);
    await sel.key("ArrowLeft", { ctrlKey: true }); // left over empty cells (and hidden C) to A
    expect(sel.active).toEqual({ row: 0, col: 0 });
  });

  it("stops the data-edge scan after EDGE_SCAN_LIMIT cells", async () => {
    const sel = driver(sheet({ rows: 1_048_576, hiddenRow: null, lastRow: 1_048_575 }));
    await sel.key("ArrowDown", { ctrlKey: true });
    expect(sel.active).toEqual({ row: EDGE_SCAN_LIMIT + 1, col: 0 });
    expect(sel.reads().cellReads).toBe(EDGE_SCAN_LIMIT + 2);
  });

  it("Home/End go along the row, with Ctrl/Cmd to A1 and the last used cell; ⇧ extends", async () => {
    const sel = driver(sheet());
    sel.select(7, 6);
    await sel.key("Home");
    expect(sel.active).toEqual({ row: 7, col: 0 });
    await sel.key("End");
    expect(sel.active).toEqual({ row: 7, col: 9 });
    await sel.key("Home", { ctrlKey: true });
    expect(sel.active).toEqual({ row: 0, col: 0 });
    await sel.key("End", { metaKey: true });
    expect(sel.active).toEqual({ row: 49, col: 9 });
    sel.select(7, 6);
    await sel.key("Home", { shiftKey: true });
    expect(sel.range).toEqual(rect(7, 0, 7, 6));
  });

  it("PgDn/PgUp move by the pane's visible rows (read only for them), skipping hidden rows", async () => {
    const sel = driver(sheet(), { pageRows: 10 });
    await sel.key("ArrowDown");
    await sel.key("Tab");
    expect(sel.reads().pageReads).toBe(0);
    sel.select(0, 0);
    await sel.key("PageDown");
    expect(sel.active).toEqual({ row: 11, col: 0 });
    await sel.key("PageDown", { shiftKey: true });
    expect(sel.range).toEqual(rect(11, 0, 21, 0));
    await sel.key("PageUp");
    expect(sel.active).toEqual({ row: 11, col: 0 });
    expect(sel.reads().pageReads).toBe(3);
  });

  it("Tab and Enter move one cell (⇧ backwards) and collapse a range", async () => {
    const sel = driver(sheet({ hiddenRow: null }));
    sel.selectRect(rect(0, 0, 2, 3));
    expect(sel.active).toEqual({ row: 2, col: 3 });
    await sel.key("Tab");
    expect([sel.active, sel.isRange]).toEqual([{ row: 2, col: 4 }, false]);
    await sel.key("Tab", { shiftKey: true });
    expect(sel.active).toEqual({ row: 2, col: 3 });
    await sel.key("Tab", { shiftKey: true }); // over hidden C
    expect(sel.active).toEqual({ row: 2, col: 1 });
    await sel.key("Enter");
    expect(sel.active).toEqual({ row: 3, col: 1 });
    await sel.key("Enter", { shiftKey: true });
    expect(sel.active).toEqual({ row: 2, col: 1 });
  });

  it("Ctrl/Cmd+A selects the current region and drops ⌘-click ranges; other keys are not handled", async () => {
    // Data in B2:D5.
    const sel = driver(sheet(), { values: (r, c) => r >= 1 && r <= 4 && c >= 1 && c <= 3 });
    sel.select(1, 1);
    sel.toggleCell(8, 8);
    sel.select(2, 3, true);
    expect(await sel.key("a", { metaKey: true })).toBe(true);
    expect(sel.ranges).toEqual([rect(1, 1, 4, 3)]);
    expect(await sel.key("A", { ctrlKey: true })).toBe(true);
    expect(sel.ranges).toEqual([SHEET_RECT]);
    expect(await sel.key("a")).toBe(false);
    expect(await sel.key("c", { metaKey: true })).toBe(false);
    expect(await sel.key("Escape")).toBe(false);
    expect(selectionKeyAction({ key: "x" }, sheet(), initialSelection(), () => 10)).toBeNull();
    expect(selectionKeyAction({ key: "a", metaKey: true }, sheet(), initialSelection(), () => 10)).toEqual({ kind: "selectAll" });
  });

  it("a plain move or click drops ⌘-click ranges; ⇧ keeps them", async () => {
    const sel = driver(sheet());
    sel.select(0, 0);
    sel.toggleCell(8, 8);
    await sel.key("ArrowDown", { shiftKey: true });
    expect(sel.ranges).toEqual([rect(0, 0), rect(8, 8, 9, 8)]);
    await sel.key("ArrowDown");
    expect(sel.ranges).toEqual([rect(10, 8)]);
  });
});

describe("select all (Excel)", () => {
  // Data in B2:D5 and G10 alone; 100 × 20 laid out (column C hidden, E6:F7 merged), used range to J50.
  const block = (r: number, c: number) => (r >= 1 && r <= 4 && c >= 1 && c <= 3) || (r === 9 && c === 6);
  const g = () => sheet({ hiddenRow: null });

  it("the corner selects the whole sheet and keeps the active cell", () => {
    const sel = driver(g());
    sel.select(2, 1);
    sel.toggleCell(7, 4); // ⌘-click: E8 becomes the active cell beside B3
    sel.corner();
    expect(sel.ranges).toEqual([SHEET_RECT]);
    expect(sel.active).toEqual({ row: 7, col: 4 });
    expect(wholeOf(sel.range)).toBe("rows");
    // A move drops the sheet selection.
    sel.select(2, 1);
    expect(sel.range).toEqual(rect(2, 1));
  });

  it("⌘A: the current region, then the sheet, then the sheet again; the active cell stays", async () => {
    const sel = driver(g(), { values: block });
    sel.select(2, 1);
    await sel.key("a", { metaKey: true });
    expect([sel.range, sel.active]).toEqual([rect(1, 1, 4, 3), { row: 2, col: 1 }]);
    await sel.key("a", { metaKey: true });
    expect([sel.range, sel.active]).toEqual([SHEET_RECT, { row: 2, col: 1 }]);
    await sel.key("a", { metaKey: true });
    expect(sel.range).toEqual(SHEET_RECT);
    // From another selection inside the region, ⌘A goes back to the region first.
    sel.select(1, 1);
    sel.select(2, 3, true);
    await sel.key("a", { metaKey: true });
    expect(sel.range).toEqual(rect(1, 1, 4, 3));
  });

  it("⌘A on an empty cell with no data around, or on a value standing alone, selects the sheet", async () => {
    const sel = driver(g(), { values: block });
    sel.select(30, 15);
    await sel.key("a", { metaKey: true });
    expect([sel.range, sel.active]).toEqual([SHEET_RECT, { row: 30, col: 15 }]);
    sel.select(9, 6);
    await sel.key("a", { metaKey: true });
    expect(sel.range).toEqual(SHEET_RECT);
    // Past the used range: nothing is read.
    const far = driver(g(), { values: block });
    far.select(80, 18);
    await far.key("a", { metaKey: true });
    expect([far.range, far.reads().cellReads]).toEqual([SHEET_RECT, 0]);
  });

  it("an empty cell touching the data (diagonals too) joins its region, as Ctrl+Shift+* does", async () => {
    const sel = driver(g(), { values: block });
    sel.select(5, 0); // A6, diagonal to B5
    await sel.key("a", { metaKey: true });
    expect([sel.range, sel.active]).toEqual([rect(1, 0, 5, 3), { row: 5, col: 0 }]);
    const r = await currentRegion({ lastRow: 49, lastCol: 9 }, { row: 0, col: 0 }, block);
    expect(r).toEqual(rect(0, 0, 4, 3));
  });

  it("the region grows over merges", async () => {
    // E6:F7 merged in sheet(); data in D5 touches it.
    const geo = sheet({ hiddenRow: null });
    const s = selectCell(geo, initialSelection(), 4, 3);
    const r = await selectAllRect(geo, s, (row, col) => (row === 4 && col === 3) || (row === 5 && col === 4));
    expect(r).toEqual(rect(4, 3, 6, 5));
  });

  it("an asynchronous reader (tiles loading) gives the same region", async () => {
    const r = await currentRegion({ lastRow: 49, lastCol: 9 }, { row: 2, col: 2 }, async (row, col) => block(row, col));
    expect(r).toEqual(rect(1, 1, 4, 3));
    const mixed = await currentRegion({ lastRow: 49, lastCol: 9 }, { row: 2, col: 2 }, (row, col) => (col === 3 ? Promise.resolve(block(row, col)) : block(row, col)));
    expect(mixed).toEqual(rect(1, 1, 4, 3));
  });

  it("a region of 1,048,576 rows is found quickly with a synchronous reader", async () => {
    // Columns A:C filled on every row of the sheet.
    const t0 = performance.now();
    let reads = 0;
    const r = await currentRegion({ lastRow: SHEET_ROWS - 1, lastCol: 2 }, { row: 500_000, col: 1 }, (_row, col) => {
      reads++;
      return col <= 2;
    });
    const ms = performance.now() - t0;
    expect(r).toEqual(rect(0, 0, SHEET_ROWS - 1, 2));
    // About one read a row each way plus the side columns once: no quadratic rescans.
    expect(reads).toBeLessThan(6 * SHEET_ROWS);
    expect(ms).toBeLessThan(3000);
  });

  it("⌘A twice on a 1,048,576-row sheet: region then sheet, quickly", async () => {
    const geo = new SheetGeometry({ rows: new Axis(SHEET_ROWS, 20), cols: new Axis(30, 64), merges: [rect(10, 5, 11, 6)], lastRow: SHEET_ROWS - 1, lastCol: 3 });
    const filled = (_row: number, col: number) => col <= 3;
    const t0 = performance.now();
    let s = selectCell(geo, initialSelection(), 700_000, 2);
    s = await selectAll(geo, s, filled);
    expect(selectionRange(geo, s)).toEqual(rect(0, 0, SHEET_ROWS - 1, 3));
    s = await selectAll(geo, s, filled);
    expect([selectionRange(geo, s), s.active]).toEqual([SHEET_RECT, { row: 700_000, col: 2 }]);
    expect(performance.now() - t0).toBeLessThan(3000);
  });
});

describe("⌘A inside an Excel table", () => {
  // Sales B2:D6: header row 2, data 3..6, no totals. Costs F2:G8: header 2, data 3..7, totals 8.
  const sales: SheetTable = { name: "Sales", range: rect(1, 1, 5, 3), headerRows: 1, totalsRows: 0, columns: ["Item", "Qty", "Price"] };
  const costs: SheetTable = { name: "Costs", range: rect(1, 5, 7, 6), headerRows: 1, totalsRows: 1 };
  const geo = new SheetGeometry({ rows: new Axis(100, 20), cols: new Axis(30, 64), merges: [], lastRow: 20, lastCol: 10 });
  // Data in both tables and in a block that touches Sales (E2:E10 next to D, and B7:D9 below it).
  const filled = (row: number, col: number) =>
    (row >= 1 && row <= 5 && col >= 1 && col <= 3) || (row >= 1 && row <= 7 && col >= 5 && col <= 6) || (col === 4 && row >= 1 && row <= 9) || (row >= 6 && row <= 8 && col >= 1 && col <= 3);
  const press = async (s: SelectionState, tables: readonly SheetTable[] | undefined = [sales, costs]) => selectAll(geo, s, filled, tables);

  it("in the data: the data, then the whole table, then the sheet; the active cell stays", async () => {
    let s = selectCell(geo, initialSelection(), 3, 2);
    s = await press(s);
    expect(selectionRange(geo, s)).toEqual(rect(2, 1, 5, 3));
    s = await press(s);
    expect(selectionRange(geo, s)).toEqual(rect(1, 1, 5, 3));
    s = await press(s);
    expect(selectionRange(geo, s)).toEqual(SHEET_RECT);
    expect(s.active).toEqual({ row: 3, col: 2 });
    s = await press(s);
    expect(selectionRange(geo, s)).toEqual(SHEET_RECT);
  });

  it("on the header row: the whole table, then the sheet", async () => {
    let s = selectCell(geo, initialSelection(), 1, 3);
    s = await press(s);
    expect(selectionRange(geo, s)).toEqual(rect(1, 1, 5, 3));
    s = await press(s);
    expect(selectionRange(geo, s)).toEqual(SHEET_RECT);
    expect(s.active).toEqual({ row: 1, col: 3 });
  });

  it("a table with a totals row: data without header and totals, then all of it", async () => {
    let s = selectCell(geo, initialSelection(), 4, 6);
    s = await press(s);
    expect(selectionRange(geo, s)).toEqual(rect(2, 5, 6, 6));
    s = await press(s);
    expect(selectionRange(geo, s)).toEqual(rect(1, 5, 7, 6));
    s = await press(s);
    expect(selectionRange(geo, s)).toEqual(SHEET_RECT);
    // On the totals row, as on the header: the table, then the sheet.
    s = await press(selectCell(geo, initialSelection(), 7, 5));
    expect(selectionRange(geo, s)).toEqual(rect(1, 5, 7, 6));
  });

  it("two tables on one sheet: each ⌘A follows the table of the active cell", async () => {
    let s = await press(selectCell(geo, initialSelection(), 2, 1));
    expect(selectionRange(geo, s)).toEqual(rect(2, 1, 5, 3));
    // A click into the other table starts its own steps.
    s = await press(selectCell(geo, s, 2, 6));
    expect(selectionRange(geo, s)).toEqual(rect(2, 5, 6, 6));
  });

  it("a table touching other data: the table wins over the current region", async () => {
    // Without tables the region spans B2:G10 (column E touches both tables, rows below too).
    const plain = await press(selectCell(geo, initialSelection(), 3, 2), []);
    expect(selectionRange(geo, plain)).toEqual(rect(1, 1, 9, 6));
    const s = await press(selectCell(geo, initialSelection(), 3, 2));
    expect(selectionRange(geo, s)).toEqual(rect(2, 1, 5, 3));
  });

  it("outside every table: region then sheet, as before", async () => {
    let s = await press(selectCell(geo, initialSelection(), 9, 4));
    expect(selectionRange(geo, s)).toEqual(rect(1, 1, 9, 6));
    s = await press(s);
    expect(selectionRange(geo, s)).toEqual(SHEET_RECT);
    s = await press(selectCell(geo, initialSelection(), 30, 20));
    expect(selectionRange(geo, s)).toEqual(SHEET_RECT);
  });

  it("another selection inside the table restarts at the first step; several ranges too", async () => {
    // Part of the data selected (B3:C4), active B3: ⌘A selects the data.
    let s = selectRect(geo, initialSelection(), rect(2, 1, 3, 2));
    s = await press(s);
    expect(selectionRange(geo, s)).toEqual(rect(2, 1, 5, 3));
    // The table selected plus an extra range: back to the data.
    const extra = { ...selectKeepingActive(geo, selectCell(geo, initialSelection(), 3, 2), sales.range), extra: [rect(15, 8)] };
    s = await press(extra);
    expect(selectionRange(geo, s)).toEqual(rect(2, 1, 5, 3));
  });

  it("header-only and header-less tables", async () => {
    const headerOnly: SheetTable = { name: "H", range: rect(30, 0, 30, 2), headerRows: 1, totalsRows: 0 };
    expect(tableDataRect(headerOnly)).toBeNull();
    let s = await press(selectCell(geo, initialSelection(), 30, 1), [headerOnly]);
    expect(selectionRange(geo, s)).toEqual(rect(30, 0, 30, 2));
    s = await press(s, [headerOnly]);
    expect(selectionRange(geo, s)).toEqual(SHEET_RECT);
    // No header, no totals: the data is the table, so the second ⌘A selects the sheet.
    const bare: SheetTable = { name: "B", range: rect(40, 0, 45, 1), headerRows: 0, totalsRows: 0 };
    s = await press(selectCell(geo, initialSelection(), 42, 0), [bare]);
    expect(selectionRange(geo, s)).toEqual(rect(40, 0, 45, 1));
    s = await press(s, [bare]);
    expect(selectionRange(geo, s)).toEqual(SHEET_RECT);
    expect(tableSelectAllRect(selectCell(geo, initialSelection(), 0, 0), rect(0, 0), [bare])).toBeNull();
  });
});

describe("whole rows and columns from headers", () => {
  it("a column header range reaches the sheet's last row; the active cell is the column's first visible cell", () => {
    // Row 4 hidden, laid out to row 100 only.
    const geo = sheet();
    const s = selectRect(geo, initialSelection(), { firstRow: 0, lastRow: SHEET_ROWS - 1, firstCol: 4, lastCol: 5 });
    expect(selectionRange(geo, s)).toEqual(rect(0, 4, SHEET_ROWS - 1, 5));
    expect(s.active).toEqual({ row: 0, col: 4 });
    expect(wholeOf(selectionRange(geo, s))).toBe("cols");
    // Rows 5–7 from their headers, dragged upwards: the anchor row stays active.
    const rows = selectRect(geo, s, { firstRow: 6, lastRow: 4, firstCol: 0, lastCol: SHEET_COLS - 1 });
    expect(selectionRange(geo, rows)).toEqual(rect(4, 0, 6, SHEET_COLS - 1));
    expect(rows.active).toEqual({ row: 6, col: 0 });
    expect(wholeOf(selectionRange(geo, rows))).toBe("rows");
    // ⇧+arrow extends from the anchor as cells.
    const ext = moveSelection(geo, rows, 1, 0, true);
    expect(ext.rect).toBeUndefined();
    // A range inside the laid-out grid keeps the anchor/active corners.
    const cells = selectRect(geo, initialSelection(), rect(1, 1, 5, 5));
    expect([cells.anchor, cells.active, cells.rect]).toEqual([{ row: 1, col: 1 }, { row: 5, col: 5 }, undefined]);
  });

  it("⌘-click on another header keeps the whole-column range beside the new one", () => {
    const geo = sheet();
    const a = selectRect(geo, initialSelection(), { firstRow: 0, lastRow: SHEET_ROWS - 1, firstCol: 1, lastCol: 1 });
    const b = addRect(geo, a, { firstRow: 0, lastRow: SHEET_ROWS - 1, firstCol: 6, lastCol: 6 });
    expect(selectionRanges(geo, b)).toEqual([rect(0, 1, SHEET_ROWS - 1, 1), rect(0, 6, SHEET_ROWS - 1, 6)]);
  });
});

describe("clamping whole ranges to the used range", () => {
  it("cuts only an axis that runs to the sheet's end", () => {
    const used = { lastRow: 201, lastCol: 5 };
    expect(clampToUsed(SHEET_RECT, used)).toEqual(rect(0, 0, 201, 5));
    expect(clampToUsed(rect(0, 2, SHEET_ROWS - 1, 3), used)).toEqual(rect(0, 2, 201, 3));
    expect(clampToUsed(rect(4, 0, 6, SHEET_COLS - 1), used)).toEqual(rect(4, 0, 6, 5));
    expect(clampToUsed(rect(300, 0, 310, 9), used)).toEqual(rect(300, 0, 310, 9));
    expect(clampToUsed(rect(300, 0, SHEET_ROWS - 1, 1), used)).toBeNull();
    expect(clampToUsed(SHEET_RECT, { lastRow: -1, lastCol: -1 })).toBeNull();
  });
});

describe("Ctrl+Space / ⇧Space (Excel)", () => {
  // Sales B2:D6: header row 2, data 3..6, no totals. Costs F2:G8: header 2, data 3..7, totals 8.
  const sales: SheetTable = { name: "Sales", range: rect(1, 1, 5, 3), headerRows: 1, totalsRows: 0 };
  const costs: SheetTable = { name: "Costs", range: rect(1, 5, 7, 6), headerRows: 1, totalsRows: 1 };
  const tables = [sales, costs];
  const geo = new SheetGeometry({ rows: new Axis(100, 20), cols: new Axis(30, 64), merges: [], lastRow: 20, lastCol: 10 });
  const at = (row: number, col: number) => selectCell(geo, initialSelection(), row, col);
  const steps = (s: SelectionState, axis: "col" | "row", n: number, t: readonly SheetTable[] | null = tables) => {
    const out: string[] = [];
    for (let i = 0; i < n; i++) {
      s = selectAxis(geo, s, axis, t);
      out.push(rangesA1([selectionRange(geo, s)]));
    }
    return { out, s };
  };

  it("the keys", () => {
    const s = at(3, 2);
    expect(selectionKeyAction({ key: " ", ctrlKey: true }, geo, s, () => 10)).toEqual({ kind: "selectAxis", axis: "col" });
    expect(selectionKeyAction({ key: " ", shiftKey: true }, geo, s, () => 10)).toEqual({ kind: "selectAxis", axis: "row" });
    // ⌘Space (the system's) and Ctrl+⇧Space are not these keys; a plain space is the editor's.
    expect(selectionKeyAction({ key: " ", metaKey: true }, geo, s, () => 10)).toBeNull();
    expect(selectionKeyAction({ key: " ", ctrlKey: true, shiftKey: true }, geo, s, () => 10)).toBeNull();
    expect(selectionKeyAction({ key: " " }, geo, s, () => 10)).toBeNull();
  });

  it("Ctrl+Space in a table: the column's data, then with header and totals, then the sheet column", () => {
    const { out, s } = steps(at(4, 6), "col", 4);
    expect(out).toEqual(["G3:G7", "G2:G8", "G1:G1048576", "G1:G1048576"]);
    // The active cell stays.
    expect(s.active).toEqual({ row: 4, col: 6 });
    // Without totals the header step still adds the header row.
    expect(steps(at(3, 2), "col", 3).out).toEqual(["C3:C6", "C2:C6", "C1:C1048576"]);
  });

  it("Ctrl+Space with several table columns selected, and from the header row", () => {
    const s = selectCell(geo, at(3, 1), 4, 2, true);
    expect(steps(s, "col", 2).out).toEqual(["B3:C6", "B2:C6"]);
    expect(steps(at(1, 3), "col", 1).out).toEqual(["D3:D6"]);
  });

  it("⇧Space in a table: the table row, then the sheet row", () => {
    const { out, s } = steps(at(4, 2), "row", 3);
    expect(out).toEqual(["B5:D5", "A5:XFD5", "A5:XFD5"]);
    expect(s.active).toEqual({ row: 4, col: 2 });
    // The totals row is a table row too.
    expect(steps(at(7, 5), "row", 1).out).toEqual(["F8:G8"]);
  });

  it("outside tables: the whole columns or rows of the selection", () => {
    expect(steps(at(12, 8), "col", 1).out).toEqual(["I1:I1048576"]);
    expect(steps(at(12, 8), "row", 1).out).toEqual(["A13:XFD13"]);
    const range = selectCell(geo, at(10, 8), 12, 9, true);
    expect(rangesA1([selectAxisRect(geo, range, "col", tables)])).toBe("I1:J1048576");
    // A selection reaching outside the table: the sheet's steps.
    const across = selectCell(geo, at(3, 2), 3, 4, true);
    expect(rangesA1([selectAxisRect(geo, across, "col", tables)])).toBe("C1:E1048576");
    // No tables given: the sheet's steps everywhere.
    expect(steps(at(3, 2), "col", 1, null).out).toEqual(["C1:C1048576"]);
  });
});
