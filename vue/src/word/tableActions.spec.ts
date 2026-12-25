import { describe, expect, it } from "vitest";
import { menuState, tableTarget } from "./tableTarget";
import { caretCellAfter, tableControls, tableEdit, tableItemEnabled, tableItemLabel } from "./wordFormatAdapter";

const cells = [0, 1].flatMap((r) => [0, 1, 2].map((c) => ({ row: r, col: c, colSpan: 1, vMerge: 0 as const, first: r * 3 + c, last: r * 3 + c })));
const tables = [{ cells }];
const t = (k: string) => k;

describe("table actions", () => {
  it("builds each TableEdit from the target (a selection of two rows inserts two)", () => {
    const one = tableTarget(tables, 4)!;
    expect(tableEdit("table", "rowAbove", one)).toEqual({ kind: "insertRows", table: 0, at: 1, count: 1, side: "above" });
    expect(tableEdit("table", "colRight", one)).toEqual({ kind: "insertColumns", table: 0, at: 1, count: 1, side: "right" });
    expect(tableEdit("table", "split", one)).toEqual({ kind: "splitCell", table: 0, row: 1, col: 1 });
    expect(tableEdit("table", "border:bottom", one)).toMatchObject({ kind: "setCellBorders", preset: "bottom" });
    expect(tableEdit("table", "border:dotted", one)).toBeNull();
    expect(tableEdit("tableShade", "#ffc000", one)).toEqual({ kind: "setCellShading", table: 0, rect: one.rect, color: "FFC000" });
    expect(tableEdit("tableShade", "", one)).toMatchObject({ color: null });
    const two = tableTarget(tables, 1, 4)!;
    expect(tableEdit("table", "rowBelow", two)).toEqual({ kind: "insertRows", table: 0, at: 1, count: 2, side: "below" });
    expect(tableEdit("table", "colDelete", two)).toEqual({ kind: "deleteColumns", table: 0, at: 1, count: 1 });
    expect(tableEdit("bold", "x", one)).toBeNull();
  });

  it("places the caret in the new row or column, and leaves it for shading", () => {
    const tg = tableTarget(tables, 4)!;
    expect(caretCellAfter(tableEdit("table", "rowBelow", tg)!, tg, { rows: 3, cols: 3 })).toEqual([2, 1]);
    expect(caretCellAfter(tableEdit("table", "rowAbove", tg)!, tg, { rows: 3, cols: 3 })).toEqual([1, 1]);
    expect(caretCellAfter(tableEdit("table", "colLeft", tg)!, tg, { rows: 2, cols: 4 })).toEqual([1, 1]);
    expect(caretCellAfter(tableEdit("table", "rowDelete", tg)!, tg, { rows: 1, cols: 3 })).toEqual([0, 1]);
    expect(caretCellAfter(tableEdit("table", "colDelete", tg)!, tg, { rows: 2, cols: 2 })).toEqual([1, 1]);
    expect(caretCellAfter(tableEdit("tableShade", "FF0000", tg)!, tg, { rows: 2, cols: 3 })).toBeNull();
  });

  it("deletes the whole table, and toggles the repeated header rows from the top", () => {
    const one = tableTarget(tables, 1)!;
    expect(tableEdit("table", "tableDelete", one)).toEqual({ kind: "deleteTable", table: 0 });
    expect(tableEdit("table", "headerRow", one)).toEqual({ kind: "setHeaderRows", table: 0, count: 1 });
    expect(tableEdit("table", "headerRow", tableTarget(tables, 1, 4)!)).toEqual({ kind: "setHeaderRows", table: 0, count: 2 });
    // Already a header: the same entry turns it off, from any row.
    const on = tableTarget([{ cells, headerRows: 1 }], 4)!;
    expect(tableEdit("table", "headerRow", on)).toEqual({ kind: "setHeaderRows", table: 0, count: 0 });
    // The size entries open a dialog, they write nothing themselves.
    expect(tableEdit("table", "colWidth", one)).toBeNull();
    expect(tableEdit("table", "rowHeight", one)).toBeNull();
  });

  it("offers the header toggle from the top row, says which way it goes, and keeps the caret for size edits", () => {
    const top = menuState(tableTarget(tables, 1));
    const low = menuState(tableTarget(tables, 4));
    expect(tableItemEnabled("headerRow", top)).toBe(true);
    expect(tableItemEnabled("headerRow", low)).toBe(false);
    expect(tableItemEnabled("headerRow", menuState(tableTarget([{ cells, headerRows: 1 }], 4)))).toBe(true);
    expect(tableItemLabel("headerRow", "wtbl_header_row", top, t)).toBe("wtbl_header_row");
    expect(tableItemLabel("headerRow", "wtbl_header_row", { ...top, headerOn: true }, t)).toBe("wtbl_header_row_off");
    expect(tableItemLabel("colWidth", "wtbl_col_width", top, t)).toBe("wtbl_col_width");
    const tg = tableTarget(tables, 4)!;
    for (const edit of [{ kind: "setColumnWidth", table: 0, col: 1, width: 2000 }, { kind: "setHeaderRows", table: 0, count: 1 }, { kind: "deleteTable", table: 0 }] as const) {
      expect(caretCellAfter(edit, tg, { rows: 2, cols: 3 })).toBeNull();
    }
  });

  it("disables the table controls outside tables, and the page break inside them", () => {
    const off = tableControls(menuState(null), t, true);
    expect(off.find((c) => c.id === "table")).toMatchObject({ disabled: true });
    expect(off.find((c) => c.id === "pageBreak")).toMatchObject({ disabled: false });
    const on = tableControls(menuState(tableTarget(tables, 4)), t, false);
    expect(on.find((c) => c.id === "table")).toMatchObject({ disabled: false });
    expect(on.find((c) => c.id === "pageBreak")).toMatchObject({ disabled: true });
  });
});
