// Struct-of-arrays decode (`decodeTileSoA`) against `decodeTile` on the codec fixtures.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { decodeTile, decodeTileSoA, decodeTileSoAData, TileSoA, tileSoATransfer, type Tile } from "./tileCodec.js";
import { encodeTile, type EncCell, type EncTile } from "./tileEncoder.testkit.js";
import { tileCellSource } from "./cellSource.js";
import { findInTiles } from "./gridFind.js";

const GOLDEN = resolve(import.meta.dirname, "../../../tests/fixtures/tile_v1.bin");

/** Every fixture of `tileCodec.spec.ts`, plus one that uses every optional section at once. */
function fixtures(): Array<[string, Uint8Array]> {
  const enc = (t: EncTile) => new Uint8Array(encodeTile(t));
  const cells: EncCell[] = [
    { row: 3, col: 7, value: 1234.5, text: "1.234,50", color: 0xff0000ff, edit: "1234.5", style: 1 },
    { row: 3, col: 8, value: "Tổng", formula: "SUM(A1:A2)", fill: { at: 1, ch: "-" } },
    { row: 3, col: 9, value: true },
    { row: 4, col: 7, value: false, align: "left" },
    { row: 4, col: 8, value: { error: "#AMBA?" }, formula: "XLOOKUP(A2,A1:A3,B1:B3)", amba: "unsupported function XLOOKUP" },
    { row: 4, col: 9, value: 3500, formula: "SUMPRODUCT(1)", amba: "", graphic: { kind: "dataBar", start: 0.1, end: 0.75, color: 0x638ec6ff } },
    { row: 5, col: 7, value: 7, graphic: { kind: "icon", set: 3, index: 2 } },
    { row: 5, col: 8, value: 42, text: "42 ", pads: [{ at: 2, ch: ")" }, { at: 0, ch: "€" }] },
    { row: 6, col: 7, value: null, style: 2 },
    { row: 6, col: 9, value: "😀 emoji", fill: { at: 0, ch: "😀" } },
  ];
  return [
    ["golden (Rust)", new Uint8Array(readFileSync(GOLDEN))],
    [
      "round trip with a *x fill",
      enc({
        row0: 10,
        col0: 2,
        rowCount: 3,
        colCount: 2,
        styles: [{}, { bold: true, fill: 0xffc7ceff, borders: [{ style: "double", color: null }, { style: "none", color: null }, { style: "thin", color: 0xff0000ff }, { style: "none", color: null }] }],
        cells: [
          { row: 10, col: 2, value: 1234, text: "₫1,234", fill: { at: 1, ch: " " }, style: 1 },
          { row: 12, col: 3, value: "Tổng", formula: "SUM(A1:A2)" },
        ],
        merges: [{ firstRow: 10, firstCol: 2, lastRow: 11, lastCol: 3 }],
        rowHidden: (r) => r === 11,
      }),
    ],
    ["section 7 only", enc({ row0: 0, col0: 0, rowCount: 3, colCount: 3, cells: [{ row: 1, col: 1, value: 3500, formula: "X()", amba: "" }] })],
    [
      "every section",
      enc({
        sheet: 2,
        row0: 3,
        col0: 7,
        rowCount: 9,
        colCount: 4,
        frozenRows: 1,
        frozenCols: 2,
        gridLines: false,
        defaultRowHeight: 18,
        defaultColWidth: 11,
        styles: [{}, { italic: true, underline: "double", vertAlign: "superscript", hAlign: "right", vAlign: "top", wrap: true, shrink: true, indent: 2, general: true, rotation: 45, fontColor: 0x00ff00ff, pattern: { name: "darkGrid", fg: 0xff0000ff, bg: 0x0000ffff } }, { fontName: "Arial", fontSize: 9, strike: true }],
        cells,
        merges: [{ firstRow: 7, firstCol: 7, lastRow: 8, lastCol: 9 }],
        rowHeight: (r) => (r === 5 ? 30 : 18),
        rowHidden: (r) => r === 9,
        colWidth: (c) => (c === 8 ? 20.5 : 11),
        colHidden: (c) => c === 10,
      }),
    ],
    ["empty tile", enc({ row0: 64, col0: 32, rowCount: 64, colCount: 32 })],
  ];
}

const header = (t: Omit<Tile, "cells" | "hiddenRows" | "hiddenCols" | "rowHeights" | "colWidths">) => [
  t.version, t.flags, t.sheet, t.row0, t.col0, t.rowCount, t.colCount, t.frozenRows, t.frozenCols, t.defaultRowHeight, t.defaultColWidth,
];

describe("decodeTileSoA (X5 P4)", () => {
  it.each(fixtures())("equals decodeTile field by field: %s", (_, bytes) => {
    const a = decodeTile(bytes);
    const b = decodeTileSoA(bytes);
    expect(header(b)).toEqual(header(a));
    expect(b.styles).toStrictEqual(a.styles);
    expect(b.merges).toStrictEqual(a.merges);
    expect(b.cellCount).toBe(a.cells.length);
    for (let i = 0; i < a.cells.length; i++) {
      expect(b.cell(i)).toStrictEqual(a.cells[i]);
      expect([b.row(i), b.col(i), b.text(i)]).toEqual([a.cells[i].row, a.cells[i].col, a.cells[i].text]);
    }
    expect(Array.from(b.data.rowHeights)).toEqual(Array.from(a.rowHeights));
    expect(Array.from(b.data.colWidths)).toEqual(Array.from(a.colWidths));
    expect(a.hiddenRows.map((_, r) => b.rowHidden(r))).toEqual(a.hiddenRows);
    expect(a.hiddenCols.map((_, c) => b.colHidden(c))).toEqual(a.hiddenCols);
    expect(b.toTile()).toStrictEqual(a);
  });

  it("builds a cell once, on first use", () => {
    const [, bytes] = fixtures()[3];
    const t = decodeTileSoA(bytes);
    expect(t.cell(0)).toBe(t.cell(0));
    expect(t.cells()[0]).toBe(t.cell(0));
  });

  it("survives postMessage: plain data, every buffer transferable and distinct", () => {
    const [, bytes] = fixtures()[3];
    const data = decodeTileSoAData(bytes);
    const transfer = tileSoATransfer(data);
    expect(transfer.length).toBe(19);
    const moved = structuredClone(data, { transfer });
    expect(data.cellRow.byteLength).toBe(0); // detached: moved, not copied
    // As JSON: the clone's typed arrays come from another realm than jsdom's.
    const plain = (t: Tile) => JSON.parse(JSON.stringify(t)) as unknown;
    const a = decodeTile(bytes);
    const b = new TileSoA(moved).toTile();
    expect(b.cells).toStrictEqual(a.cells);
    expect(plain(b)).toEqual(plain(a));
  });

  it("paints and finds the same through the cell source and findInTiles", () => {
    const [, bytes] = fixtures()[3];
    const a = decodeTile(bytes);
    const b = decodeTileSoA(bytes);
    const sa = tileCellSource(() => a, 32);
    const sb = tileCellSource(() => b, 32);
    for (let r = 2; r < 13; r++) {
      for (let c = 6; c < 12; c++) expect(sb.cellAt(r, c)).toStrictEqual(sa.cellAt(r, c));
      const ra: unknown[] = [];
      const rb: unknown[] = [];
      sa.forRow(r, 0, 40, (x) => ra.push(x));
      sb.forRow(r, 0, 40, (x) => rb.push(x));
      expect(rb).toStrictEqual(ra);
    }
    for (const q of ["tổng", "4", "emoji", "#amba"]) expect(findInTiles([b], q)).toEqual(findInTiles([a], q));
  });

  it("rejects the same bad input as decodeTile", () => {
    const golden = new Uint8Array(readFileSync(GOLDEN));
    const bad: Uint8Array[] = [new Uint8Array([1, 2, 3, 4]), new Uint8Array([65, 77]), golden.slice(0, golden.length - 1), new Uint8Array([...golden, 0])];
    const newer = golden.slice();
    newer[4] = 2;
    bad.push(newer);
    // Every truncation point of a tile with every section.
    const full = fixtures()[3][1];
    for (let n = 0; n < full.length; n += 7) bad.push(full.slice(0, n));
    for (const b of bad) {
      let ea: unknown = null;
      let eb: unknown = null;
      try {
        decodeTile(b);
      } catch (e) {
        ea = e;
      }
      try {
        decodeTileSoA(b);
      } catch (e) {
        eb = e;
      }
      expect(ea, `${b.length} bytes`).not.toBeNull();
      expect(eb, `${b.length} bytes`).not.toBeNull();
    }
  });
});
