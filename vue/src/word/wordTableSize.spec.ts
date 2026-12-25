import { describe, expect, it } from "vitest";
import type { DocxTableMap, DocxFragmentInfo } from "./types";
import { firstParagraphOfTable, tableTarget } from "./tableTarget";
import { borderAt, cmToTwips, columnWidthFromCm, draggedWidth, MAX_COL_TWIPS, MIN_COL_TWIPS, rowHeightEdit, twipsToCm } from "./wordTableSize";

/** A 2 x 2 table, paragraphs 1..4: cell boxes 72..222 and 226..376, rows 118..144 and 148..174. */
const tables: DocxTableMap[] = [
  {
    grid: [3000, 3000],
    cells: [
      { row: 0, col: 0, colSpan: 1, vMerge: 0, first: 1, last: 1 },
      { row: 0, col: 1, colSpan: 1, vMerge: 0, first: 2, last: 2 },
      { row: 1, col: 0, colSpan: 1, vMerge: 0, first: 3, last: 3 },
      { row: 1, col: 1, colSpan: 1, vMerge: 0, first: 4, last: 4 },
    ],
  },
];
const frag = (paragraph: number, x: number, y: number): DocxFragmentInfo => ({ paragraph, page: 0, rect: { x: x + 4, y: y + 2, w: 140, h: 20 }, start: 0, end: 1, text: "x", cell: { x, y, w: 150, h: 26 } });
const frags = [frag(1, 72, 118), frag(2, 226, 118), frag(3, 72, 148), frag(4, 226, 148)];

describe("table sizes in centimetres and twips", () => {
  it("converts both ways with two decimals", () => {
    expect(cmToTwips(2.54)).toBe(1440);
    expect(cmToTwips(4)).toBe(2268);
    expect(twipsToCm(3000)).toBe(5.29);
    expect(twipsToCm(cmToTwips(7.5))).toBe(7.5);
  });

  it("a drag adds its points to the width and stays within the limits", () => {
    expect(draggedWidth(3000, 30)).toBe(3600);
    expect(draggedWidth(3000, -30)).toBe(2400);
    expect(draggedWidth(3000, -5000)).toBe(MIN_COL_TWIPS);
    expect(draggedWidth(3000, 5000)).toBe(MAX_COL_TWIPS);
  });

  it("builds the column and row edits, null outside the limits", () => {
    const tg = tableTarget(tables, 4)!;
    expect(columnWidthFromCm(tg, 4)).toEqual({ kind: "setColumnWidth", table: 0, col: 1, width: 2268 });
    expect(columnWidthFromCm(tg, 0)).toBeNull();
    expect(columnWidthFromCm(tg, Number.NaN)).toBeNull();
    expect(rowHeightEdit(tg, "atLeast", 1)).toEqual({ kind: "setRowHeight", table: 0, at: 1, count: 1, rule: "atLeast", twips: 567 });
    expect(rowHeightEdit(tg, "auto", Number.NaN)).toMatchObject({ rule: "auto", twips: 0 });
    expect(rowHeightEdit(tg, "exact", 0)).toBeNull();
    expect(rowHeightEdit(tableTarget(tables, 1, 4)!, "exact", 1)).toMatchObject({ at: 0, count: 2 });
  });
});

describe("column borders under the pointer", () => {
  it("finds the border right of a cell and the one left of the next, both for the same column", () => {
    const right = borderAt(tables, frags, 0, 223, 125, 4);
    expect(right).toMatchObject({ table: 0, col: 0, x: 222, twips: 3000, y0: 118, y1: 174 });
    expect(borderAt(tables, frags, 0, 227, 125, 4)).toMatchObject({ col: 0, x: 226 });
  });

  it("takes the nearer border when two are in reach", () => {
    expect(borderAt(tables, frags, 0, 225, 125, 4)).toMatchObject({ x: 226 });
    expect(borderAt(tables, frags, 0, 223, 125, 4)).toMatchObject({ x: 222 });
  });

  it("finds nothing away from a border, above or below the table, or at the table's own left edge", () => {
    expect(borderAt(tables, frags, 0, 150, 125, 4)).toBeNull();
    expect(borderAt(tables, frags, 0, 222, 60, 4)).toBeNull();
    expect(borderAt(tables, frags, 0, 72, 125, 4)).toBeNull();
    // The right edge of the last column is a border too (it widens the column).
    expect(borderAt(tables, frags, 0, 376, 125, 4)).toMatchObject({ col: 1 });
  });

  it("a merged cell's right edge is its last grid column's border; no grid means no drag", () => {
    const merged: DocxTableMap[] = [{ grid: [2000, 2000, 2000], cells: [{ row: 0, col: 0, colSpan: 2, vMerge: 0, first: 1, last: 1 }, { row: 0, col: 2, colSpan: 1, vMerge: 0, first: 2, last: 2 }] }];
    const f = [{ ...frag(1, 72, 118), cell: { x: 72, y: 118, w: 200, h: 26 } }, frag(2, 276, 118)];
    expect(borderAt(merged, f, 0, 272, 125, 4)).toMatchObject({ col: 1, twips: 2000 });
    expect(borderAt([{ cells: merged[0].cells }], f, 0, 272, 125, 4)).toBeNull();
  });
});

describe("where the caret goes after a table is deleted", () => {
  it("is the table's first paragraph, since the paragraph after it takes that index", () => {
    expect(firstParagraphOfTable(tables, 0)).toBe(1);
    expect(firstParagraphOfTable(tables, 3)).toBeNull();
    expect(firstParagraphOfTable([{ cells: [], part: "word/header1.xml", index: 0 }], 0, "word/header1.xml")).toBeNull();
  });
});
