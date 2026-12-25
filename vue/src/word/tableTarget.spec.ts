import { describe, expect, it } from "vitest";
import type { DocxTableCell, DocxTableMap, DocxPageLayout } from "./types";
import { adjacentCell, allTables, cellOfParagraph, menuState, paragraphOfCell, tableTarget } from "./tableTarget";
import { tableEdit } from "./wordFormatAdapter";
import { routePaste } from "./wordPasteRoute";

const cell = (row: number, col: number, first: number, extra: Partial<DocxTableCell> = {}): DocxTableCell => ({ row, col, colSpan: 1, vMerge: 0, first, last: first, ...extra });

/** Paragraph 0 before; table 0: 3x3 from paragraph 1 (cells 1..9); paragraph 10 after; table 1: one cell (11). */
const plain: DocxTableMap[] = [
  { cells: [0, 1, 2].flatMap((r) => [0, 1, 2].map((c) => cell(r, c, 1 + r * 3 + c))) },
  { cells: [cell(0, 0, 11)] },
];

/** Row 0: [a (2 wide)] [b]; rows 1-2: [c (restart)] [d] [e] / [continue] [f] [g]. */
const merged: DocxTableMap[] = [
  {
    cells: [
      cell(0, 0, 0, { colSpan: 2 }),
      cell(0, 2, 1),
      cell(1, 0, 2, { vMerge: 1 }),
      cell(1, 1, 3),
      cell(1, 2, 4),
      cell(2, 0, 5, { vMerge: 2 }),
      cell(2, 1, 6),
      cell(2, 2, 7),
    ],
  },
];

describe("tableTarget", () => {
  it("is null outside tables and without a map", () => {
    expect(tableTarget(plain, 0)).toBeNull();
    expect(tableTarget(plain, 10)).toBeNull();
    expect(tableTarget(undefined, 3)).toBeNull();
    expect(cellOfParagraph(plain, 10)).toBeNull();
  });

  it("maps a caret to the table, row and column", () => {
    const t = tableTarget(plain, 5)!;
    expect(t).toMatchObject({ table: 0, rect: { row: 1, col: 1, rows: 1, cols: 1 }, rows: 3, cols: 3, anchorMerged: false });
    expect(tableTarget(plain, 11)).toMatchObject({ table: 1, rect: { row: 0, col: 0, rows: 1, cols: 1 }, rows: 1, cols: 1 });
  });

  it("maps a drag across cells to the bounding rectangle", () => {
    expect(tableTarget(plain, 2, 9)!.rect).toEqual({ row: 0, col: 1, rows: 3, cols: 2 });
    expect(tableTarget(plain, 4, 5)!.rect).toEqual({ row: 1, col: 0, rows: 1, cols: 2 });
  });

  it("is null when the selection leaves its table", () => {
    expect(tableTarget(plain, 5, 11)).toBeNull();
    expect(tableTarget(plain, 0, 5)).toBeNull();
  });

  it("reads grid columns and merged extents", () => {
    expect(tableTarget(merged, 1)!.rect).toEqual({ row: 0, col: 2, rows: 1, cols: 1 });
    const wide = tableTarget(merged, 0)!;
    expect(wide.rect).toEqual({ row: 0, col: 0, rows: 1, cols: 2 });
    expect(wide.anchorMerged).toBe(true);
    // Both the restart cell and its continue cell are the same 2-row cell.
    expect(tableTarget(merged, 2)!.rect).toEqual({ row: 1, col: 0, rows: 2, cols: 1 });
    expect(tableTarget(merged, 5)!.rect).toEqual({ row: 1, col: 0, rows: 2, cols: 1 });
    expect(tableTarget(merged, 5)!.rows).toBe(3);
  });

  it("inserts rows next to the caret's own row, also in a cell merged down (wh2-14)", () => {
    // Word: one row below the caret's row, inside the merge; not two rows below the whole merge.
    expect(tableTarget(merged, 2)!.rowRange).toEqual({ row: 1, rows: 1 });
    expect(tableEdit("table", "rowBelow", tableTarget(merged, 2)!)).toEqual({ kind: "insertRows", table: 0, at: 1, count: 1, side: "below" });
    expect(tableEdit("table", "rowAbove", tableTarget(merged, 3)!)).toEqual({ kind: "insertRows", table: 0, at: 1, count: 1, side: "above" });
    // A paragraph of the continue cell sits in the merge's last row.
    expect(tableTarget(merged, 5)!.rowRange).toEqual({ row: 2, rows: 1 });
    // A selection counts the rows its cells cover.
    expect(tableTarget(merged, 1, 2)!.rowRange).toEqual({ row: 0, rows: 3 });
  });

  it("deletes only the caret's row and column, also in a merged cell", () => {
    // Word removes the caret's row of a merge (it gets shorter) and the caret's column of a gridSpan.
    expect(tableEdit("table", "rowDelete", tableTarget(merged, 2)!)).toEqual({ kind: "deleteRows", table: 0, at: 1, count: 1 });
    expect(tableEdit("table", "rowDelete", tableTarget(merged, 5)!)).toEqual({ kind: "deleteRows", table: 0, at: 2, count: 1 });
    expect(tableEdit("table", "colDelete", tableTarget(merged, 0)!)).toEqual({ kind: "deleteColumns", table: 0, at: 0, count: 1 });
    // A selection over whole merged cells deletes what it covers.
    expect(tableEdit("table", "rowDelete", tableTarget(merged, 1, 2)!)).toEqual({ kind: "deleteRows", table: 0, at: 0, count: 3 });
    expect(tableEdit("table", "colDelete", tableTarget(merged, 0, 1)!)).toEqual({ kind: "deleteColumns", table: 0, at: 0, count: 3 });
  });

  it("finds the paragraph for a cell, through merges and clamping", () => {
    expect(paragraphOfCell(plain, 0, 2, 1)).toBe(8);
    expect(paragraphOfCell(plain, 0, 9, 9)).toBe(9);
    expect(paragraphOfCell(merged, 0, 0, 1)).toBe(0);
    expect(paragraphOfCell(merged, 0, 2, 0)).toBe(2);
    expect(paragraphOfCell(plain, 5, 0, 0)).toBeNull();
  });
});

describe("menuState", () => {
  it("is all off outside tables", () => {
    expect(menuState(null)).toEqual({ inTable: false, canMerge: false, canSplit: false, canDeleteRow: false, canDeleteColumn: false, headerOn: false, canHeader: false });
  });

  it("merges only more than one cell, splits only a merged cell", () => {
    expect(menuState(tableTarget(plain, 5))).toMatchObject({ inTable: true, canMerge: false, canSplit: false, canDeleteRow: true, canDeleteColumn: true });
    expect(menuState(tableTarget(plain, 1, 5))).toMatchObject({ canMerge: true, canSplit: false });
    expect(menuState(tableTarget(merged, 0))).toMatchObject({ canMerge: true, canSplit: true });
  });

  it("does not delete every row or column", () => {
    expect(menuState(tableTarget(plain, 11))).toMatchObject({ canDeleteRow: false, canDeleteColumn: false });
    expect(menuState(tableTarget(plain, 1, 9))).toMatchObject({ canDeleteRow: false, canDeleteColumn: false });
  });
});

describe("tables of headers and footers (F-w-hdr2)", () => {
  const BASE = 1 << 30;
  const story = (part: string, index: number, first: number): DocxTableMap => ({ part, index, cells: [cell(0, 0, first), cell(0, 1, first + 1), cell(1, 0, first + 2), cell(1, 1, first + 3)] });
  const layout = { tables: plain, storyTables: [story("word/header1.xml", 0, BASE), story("word/footer1.xml", 1, BASE + 4)] } as unknown as DocxPageLayout;
  const all = allTables(layout)!;

  it("joins the body's tables and the stories', body first", () => {
    expect(all).toHaveLength(4);
    expect(allTables({ tables: plain } as unknown as DocxPageLayout)).toBe(plain);
    expect(allTables(layout)).toBe(all);
  });

  it("names the part and the table's index inside it", () => {
    expect(tableTarget(all, BASE + 3)).toMatchObject({ table: 0, part: "word/header1.xml", rect: { row: 1, col: 1, rows: 1, cols: 1 }, rows: 2, cols: 2 });
    expect(tableTarget(all, BASE + 5)).toMatchObject({ table: 1, part: "word/footer1.xml" });
    expect(tableTarget(all, 5)!.part).toBeUndefined();
    expect(tableTarget(all, BASE + 1, BASE + 6)).toBeNull();
  });

  it("finds a header cell's paragraph by part", () => {
    expect(paragraphOfCell(all, 0, 1, 0, "word/header1.xml")).toBe(BASE + 2);
    expect(paragraphOfCell(all, 1, 0, 1, "word/footer1.xml")).toBe(BASE + 5);
    expect(paragraphOfCell(all, 0, 1, 0)).toBe(4);
    expect(paragraphOfCell(all, 0, 0, 0, "word/footer1.xml")).toBeNull();
  });

  it("routes a paste in a header cell to a fill of that table with the part", () => {
    expect(routePaste(all, BASE + 3, null)).toEqual({ kind: "fill", table: 0, row: 1, col: 1, part: "word/header1.xml" });
    expect(routePaste(all, 5, null)).toEqual({ kind: "fill", table: 0, row: 1, col: 1 });
    expect(routePaste(all, 0, null)).toEqual({ kind: "insert" });
  });
});

describe("adjacentCell (Tab in a table)", () => {
  it("goes on in reading order and into the next row", () => {
    expect(adjacentCell(plain, 5, 1)).toMatchObject({ row: 1, col: 2, first: 6 });
    expect(adjacentCell(plain, 3, 1)).toMatchObject({ row: 1, col: 0, first: 4 });
    expect(adjacentCell(plain, 4, -1)).toMatchObject({ row: 0, col: 2, first: 3 });
  });

  it("reports the ends of a table and nothing outside one", () => {
    expect(adjacentCell(plain, 9, 1)).toBe("end");
    expect(adjacentCell(plain, 1, -1)).toBe("start");
    expect(adjacentCell(plain, 11, 1)).toBe("end");
    expect(adjacentCell(plain, 0, 1)).toBeNull();
    expect(adjacentCell(undefined, 3, 1)).toBeNull();
  });

  it("skips the continuation of a vertical merge", () => {
    expect(adjacentCell(merged, 0, 1)).toMatchObject({ row: 0, col: 2, first: 1 });
    expect(adjacentCell(merged, 6, -1)).toMatchObject({ row: 1, col: 2, first: 4 });
    expect(adjacentCell(merged, 4, 1)).toMatchObject({ row: 2, col: 1, first: 6 });
  });
});
