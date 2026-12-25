import { describe, expect, it } from "vitest";
import { shallowRef } from "vue";
import type { CellRect, SheetGeometry } from "amba-office-render";
import { multiCopyBlock, placeOf, rangesA1, rangesHave, withoutCell } from "amba-office-render";
import { useSheetSelection } from "./useSheetSelection";

const rect = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol): CellRect => ({ firstRow, firstCol, lastRow, lastCol });

function selection() {
  return useSheetSelection({ geometry: shallowRef<SheetGeometry | null>(null), cellLoaded: async () => null, pageRows: () => 10, reveal: () => {} });
}

describe("multi-range selection", () => {
  it("takes one cell out of a rectangle as at most four rectangles", () => {
    const left = withoutCell(rect(0, 0, 2, 2), 1, 1);
    expect(left).toEqual([rect(0, 0, 0, 2), rect(2, 0, 2, 2), rect(1, 0), rect(1, 2)]);
    expect(left.reduce((n, r) => n + (r.lastRow - r.firstRow + 1) * (r.lastCol - r.firstCol + 1), 0)).toBe(8);
    expect(rangesHave(left, 1, 1)).toBe(false);
    expect(withoutCell(rect(0, 0), 0, 0)).toEqual([]);
    expect(withoutCell(rect(0, 0), 5, 5)).toEqual([rect(0, 0)]);
  });

  it("adds ranges with ⌘-click, keeps them on ⇧ and drops them on a plain click", () => {
    const sel = selection();
    sel.select(0, 0);
    sel.toggleCell(2, 3);
    sel.toggleCell(4, 1);
    sel.select(6, 2, true); // ⇧ extends the last range
    expect(sel.ranges.value).toEqual([rect(0, 0), rect(2, 3), rect(4, 1, 6, 2)]);
    expect(sel.isRange.value).toBe(true);
    expect(sel.active.value).toEqual({ row: 6, col: 2 });
    sel.select(9, 9);
    expect(sel.ranges.value).toEqual([rect(9, 9)]);
    expect(sel.isRange.value).toBe(false);
  });

  it("takes a selected cell out on ⌘-click, but never the only one", () => {
    const sel = selection();
    sel.select(0, 0);
    sel.toggleCell(0, 0);
    expect(sel.ranges.value).toEqual([rect(0, 0)]);
    sel.toggleCell(3, 3);
    sel.toggleCell(0, 0);
    expect(sel.ranges.value).toEqual([rect(3, 3)]);
    sel.selectRect(rect(0, 0, 0, 2));
    sel.toggleCell(0, 1);
    expect(sel.ranges.value).toEqual([rect(0, 0), rect(0, 2)]);
    expect(sel.active.value).toEqual({ row: 0, col: 2 });
  });

  it("adds a header's rows or columns beside the other ranges", () => {
    const sel = selection();
    sel.selectRect(rect(0, 0, 1, 1));
    sel.addRect(rect(0, 4, 99, 4));
    sel.selectRect(rect(0, 4, 99, 5), true); // a ⌘-drag over the headers
    expect(sel.ranges.value).toEqual([rect(0, 0, 1, 1), rect(0, 4, 99, 5)]);
    expect(rangesA1(sel.ranges.value)).toBe("A1:B2,E1:F100");
  });

  it("copies as one block only ranges sharing rows or columns, as Excel does", () => {
    expect(multiCopyBlock([rect(0, 3, 2, 3), rect(0, 0, 2, 1)])).toEqual({ rows: [0, 1, 2], cols: [0, 1, 3] });
    expect(multiCopyBlock([rect(5, 0, 5, 1), rect(1, 0, 2, 1)])).toEqual({ rows: [1, 2, 5], cols: [0, 1] });
    expect(multiCopyBlock([rect(0, 0), rect(1, 1)])).toBeNull();
  });

  it("reports every range in the place", () => {
    const place = placeOf("Bảng 1", [rect(0, 0, 2, 1), rect(4, 3)]);
    expect(place).toEqual({ kind: "cell", sheet: "Bảng 1", range: "A1:B3,D5" });
  });
});
