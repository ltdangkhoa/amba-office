import { describe, expect, it } from "vitest";
import { shallowRef } from "vue";
import { Axis, SHEET_COLS, SHEET_ROWS, structureMenu, wholeOf } from "amba-office-render";
import { SheetGeometry, type CellRect } from "amba-office-render";
import { useSheetSelection } from "./useSheetSelection";

// A header selects to the sheet's end, the corner and ⌘A the sheet; `range`
// keeps that extent, `usedRange` cuts it to the data for what walks cells.
const R = SHEET_ROWS - 1;
const C = SHEET_COLS - 1;
const rect = (firstRow: number, firstCol: number, lastRow: number, lastCol: number): CellRect => ({ firstRow, firstCol, lastRow, lastCol });
const USED = { lastRow: 201, lastCol: 5 };

/** Data to F202 (0-based row 201, col 5), filled in B2:D5 and A10:F202; the display pads past it. */
function selection() {
  const geo = new SheetGeometry({ rows: new Axis(240, 20), cols: new Axis(30, 64), lastRow: 201, lastCol: 5 });
  const filled = (row: number, col: number) => (row >= 1 && row <= 4 && col >= 1 && col <= 3) || (row >= 9 && row <= 201 && col <= 5);
  return useSheetSelection({ geometry: shallowRef<SheetGeometry | null>(geo), cellLoaded: async () => null, pageRows: () => 10, reveal: () => {}, filledNow: filled });
}

const key = (k: string, meta = false) => ({ key: k, metaKey: meta, ctrlKey: false, shiftKey: false, altKey: false }) as KeyboardEvent;
const tick = () => new Promise((r) => setTimeout(r, 0));

describe("header selection to the sheet's end", () => {
  it("column headers: whole columns in range, the used rows in usedRange", () => {
    const sel = selection();
    sel.selectRect(rect(0, 2, R, 3));
    expect(sel.range.value).toEqual(rect(0, 2, R, 3));
    expect(sel.usedRange.value).toEqual(rect(0, 2, 201, 3));
    expect(sel.active.value).toEqual({ row: 0, col: 2 });
    expect(wholeOf(sel.range.value, USED)).toBe("cols");
  });

  it("row headers", () => {
    const sel = selection();
    sel.selectRect(rect(4, 0, 6, C));
    expect(sel.range.value).toEqual(rect(4, 0, 6, C));
    expect(sel.usedRange.value).toEqual(rect(4, 0, 6, 5));
    expect(wholeOf(sel.range.value)).toBe("rows");
  });

  it("a range that only reaches the used edge is cells: the dialog and all six entries", () => {
    const sel = selection();
    sel.selectRect(rect(0, 2, 201, 3)); // C1:D202
    expect(sel.range.value).toEqual(sel.usedRange.value);
    expect(wholeOf(sel.range.value, USED)).toBeNull();
    expect(structureMenu(sel.range.value, USED)).toHaveLength(6);
  });

  it("a cell click or a move drops the header extent", () => {
    const sel = selection();
    sel.selectRect(rect(0, 2, R, 2));
    sel.select(3, 3);
    expect(sel.range.value).toEqual(rect(3, 3, 3, 3));
    sel.selectRect(rect(0, 2, R, 2));
    sel.move(1, 0, true);
    expect(sel.range.value.lastRow).toBeLessThan(R);
  });

  it("⌘-click on a header keeps the earlier header's extent; usedRanges cut both", () => {
    const sel = selection();
    sel.selectRect(rect(0, 1, R, 1));
    sel.addRect(rect(0, 4, R, 4));
    expect(sel.ranges.value).toEqual([rect(0, 1, R, 1), rect(0, 4, R, 4)]);
    expect(sel.usedRanges.value).toEqual([rect(0, 1, 201, 1), rect(0, 4, 201, 4)]);
  });

  it("the corner selects the sheet and keeps the active cell", () => {
    const sel = selection();
    sel.select(7, 4);
    sel.selectSheet();
    expect(sel.range.value).toEqual(rect(0, 0, R, C));
    expect(sel.usedRange.value).toEqual(rect(0, 0, 201, 5));
    expect(sel.active.value).toEqual({ row: 7, col: 4 });
  });

  it("⌘A: the current region, then the sheet; an isolated empty cell: the sheet at once", async () => {
    const sel = selection();
    sel.select(2, 1); // B3 in B2:D5
    expect(sel.handleKey(key("a", true))).toBe(true);
    await tick();
    expect(sel.range.value).toEqual(rect(1, 1, 4, 3));
    expect(sel.active.value).toEqual({ row: 2, col: 1 });
    sel.handleKey(key("a", true));
    await tick();
    expect(sel.range.value).toEqual(rect(0, 0, R, C));
    sel.select(220, 20);
    sel.handleKey(key("a", true));
    await tick();
    expect(sel.range.value).toEqual(rect(0, 0, R, C));
  });

  it("a ⌘A whose answer comes after another selection is dropped", async () => {
    const geo = new SheetGeometry({ rows: new Axis(240, 20), cols: new Axis(30, 64), lastRow: 201, lastCol: 5 });
    const sel = useSheetSelection({ geometry: shallowRef<SheetGeometry | null>(geo), cellLoaded: async () => null, pageRows: () => 10, reveal: () => {} });
    sel.select(2, 1);
    sel.handleKey(key("a", true));
    sel.select(5, 5);
    for (let i = 0; i < 5; i++) await tick();
    expect(sel.range.value).toEqual(rect(5, 5, 5, 5));
  });
});
