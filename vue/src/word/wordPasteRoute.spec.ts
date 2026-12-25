import { describe, expect, it } from "vitest";
import type { DocxTableMap } from "./types";
import { routePaste } from "./wordPasteRoute";

// Paragraph 0 is body text, 1..9 are the cells of a 3 x 3 table (one paragraph each), 10 is body text.
const cells = Array.from({ length: 9 }, (_, i) => ({ row: Math.floor(i / 3), col: i % 3, colSpan: 1, vMerge: 0 as const, first: i + 1, last: i + 1 }));
const tables: DocxTableMap[] = [{ cells }];
const at = (paragraph: number, offset = 0) => ({ paragraph, offset });

describe("routePaste", () => {
  it("inserts at a caret outside tables", () => {
    expect(routePaste(tables, 0, null)).toEqual({ kind: "insert" });
    expect(routePaste(tables, 10, null)).toEqual({ kind: "insert" });
    expect(routePaste(undefined, 3, null)).toEqual({ kind: "insert" });
  });

  it("fills from the caret cell: B2 is table 0, row 1, column 1", () => {
    expect(routePaste(tables, 5, null)).toEqual({ kind: "fill", table: 0, row: 1, col: 1 });
    expect(routePaste(tables, 1, null)).toEqual({ kind: "fill", table: 0, row: 0, col: 0 });
  });

  it("starts at the merged cell's top-left when the caret is in a merged cell", () => {
    const merged: DocxTableMap[] = [
      {
        cells: [
          { row: 0, col: 0, colSpan: 2, vMerge: 0, first: 1, last: 1 },
          { row: 0, col: 2, colSpan: 1, vMerge: 0, first: 2, last: 2 },
        ],
      },
    ];
    expect(routePaste(merged, 1, null)).toEqual({ kind: "fill", table: 0, row: 0, col: 0 });
  });

  it("replaces a selection outside tables", () => {
    expect(routePaste(tables, 0, [at(0, 6), at(0, 11)])).toEqual({ kind: "replace", from: at(0, 6), to: at(0, 11) });
    expect(routePaste(tables, 10, [at(10, 0), at(10, 3)])).toEqual({ kind: "replace", from: at(10, 0), to: at(10, 3) });
  });

  it("fills from the cell for a selection inside one cell", () => {
    expect(routePaste(tables, 5, [at(5, 0), at(5, 2)])).toEqual({ kind: "fill", table: 0, row: 1, col: 1 });
  });

  it("leaves a selection that crosses or touches a table to the text paste", () => {
    // From the paragraph before to the one after the table, from the text into a cell, across cells.
    expect(routePaste(tables, 0, [at(0, 2), at(10, 1)])).toEqual({ kind: "text" });
    expect(routePaste(tables, 0, [at(0, 2), at(4, 1)])).toEqual({ kind: "text" });
    expect(routePaste(tables, 4, [at(4, 0), at(10, 1)])).toEqual({ kind: "text" });
    expect(routePaste(tables, 2, [at(2, 0), at(6, 1)])).toEqual({ kind: "text" });
  });
});
