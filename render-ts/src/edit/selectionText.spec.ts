// The place and the capped TSV of a grid selection.
import { describe, expect, it } from "vitest";
import { Axis } from "../grid/axis.js";
import type { CellRef } from "../grid/cellSource.js";
import { SheetGeometry } from "../grid/geometry.js";
import { multiCopyBlock, placeOf, rangeA1, rangesA1, rawValue, rectHas, selectionsTsv, selectionTsv, TEXT_MAX_BYTES, TEXT_MAX_CELLS } from "./selectionText.js";

const geo = (hiddenRow?: number, hiddenCol?: number) =>
  new SheetGeometry({
    rows: new Axis(200_000, 20, hiddenRow === undefined ? [] : [{ first: hiddenRow, last: hiddenRow, size: 0 }]),
    cols: new Axis(100, 64, hiddenCol === undefined ? [] : [{ first: hiddenCol, last: hiddenCol, size: 0 }]),
    lastRow: 199_999,
    lastCol: 99,
  });
const text = (t: string): CellRef => ({ cell: { value: { kind: "text", value: t }, text: t, formula: null, align: "left" }, style: {} }) as unknown as CellRef;
const num = (v: number, shown: string): CellRef => ({ cell: { value: { kind: "number", value: v }, text: shown, formula: null, align: "right" }, style: {} }) as unknown as CellRef;
const all = { loaded: () => true, at: (r: number, c: number) => text(`${r}.${c}`) };

describe("selection place and text", () => {
  it("places carry the sheet and a normalized A1 range", () => {
    expect(rangeA1({ firstRow: 11, lastRow: 11, firstCol: 1, lastCol: 1 })).toBe("B12");
    expect(placeOf("Bảng 1", { firstRow: 11, lastRow: 19, firstCol: 1, lastCol: 3 })).toEqual({ kind: "cell", sheet: "Bảng 1", range: "B12:D20" });
    expect(placeOf("KQKD", { firstRow: 0, lastRow: 0, firstCol: 26, lastCol: 27 })).toEqual({ kind: "cell", sheet: "KQKD", range: "AA1:AB1" });
    expect(placeOf(null, { firstRow: 0, lastRow: 0, firstCol: 0, lastCol: 0 })).toEqual({ kind: "cell", range: "A1" });
  });

  it("TSV of displayed values, hidden rows and columns left out, tabs and newlines flattened", () => {
    const g = geo(1, 1);
    const cell = { loaded: () => true, at: (r: number, c: number) => (r === 2 && c === 2 ? text("a\tb\nc") : num(r * 10 + c, `#${r}${c}`)) };
    expect(selectionTsv(g, { firstRow: 0, lastRow: 2, firstCol: 0, lastCol: 2 }, cell)).toEqual({ text: "#00\t#02\n#20\ta b c", truncated: false });
  });

  it("cells of tiles not loaded are empty and mark the text truncated", () => {
    const cell = { loaded: (r: number) => r < 1, at: all.at };
    expect(selectionTsv(geo(), { firstRow: 0, lastRow: 1, firstCol: 0, lastCol: 1 }, cell)).toEqual({ text: "0.0\t0.1\n\t", truncated: true });
  });

  it("whole columns and whole rows copy up to the used range's end", () => {
    const small = new SheetGeometry({ rows: new Axis(100, 20), cols: new Axis(30, 64), lastRow: 2, lastCol: 1 });
    expect(selectionTsv(small, { firstRow: 0, lastRow: 1_048_575, firstCol: 1, lastCol: 1 }, all)).toEqual({ text: "0.1\n1.1\n2.1", truncated: false });
    expect(selectionTsv(small, { firstRow: 1, lastRow: 1, firstCol: 0, lastCol: 16_383 }, all)).toEqual({ text: "1.0\t1.1", truncated: false });
    // A range that stops short of the sheet's end is copied as selected, past the data too.
    expect(selectionTsv(small, { firstRow: 2, lastRow: 3, firstCol: 1, lastCol: 1 }, all).text).toBe("2.1\n3.1");
    const empty = new SheetGeometry({ rows: new Axis(100, 20), cols: new Axis(30, 64), lastRow: -1, lastCol: -1 });
    expect(selectionTsv(empty, { firstRow: 0, lastRow: 1_048_575, firstCol: 0, lastCol: 16_383 }, all)).toEqual({ text: "", truncated: false });
  });

  it("stops at 10,000 cells, whole rows only", () => {
    const r = selectionTsv(geo(), { firstRow: 0, lastRow: 9_999, firstCol: 0, lastCol: 2 }, all);
    expect(r.truncated).toBe(true);
    expect(r.text.split("\n")).toHaveLength(Math.floor(TEXT_MAX_CELLS / 3));
    const exact = selectionTsv(geo(), { firstRow: 0, lastRow: 4_999, firstCol: 0, lastCol: 1 }, all);
    expect(exact.truncated).toBe(false);
    expect(exact.text.split("\n")).toHaveLength(5_000);
  });

  it("stops at 256 KB", () => {
    const long = "ệ".repeat(1000); // 3 bytes each
    const r = selectionTsv(geo(), { firstRow: 0, lastRow: 199, firstCol: 0, lastCol: 0 }, { loaded: () => true, at: () => text(long) });
    expect(r.truncated).toBe(true);
    const lines = r.text.split("\n");
    expect(lines).toHaveLength(Math.floor((TEXT_MAX_BYTES + 1) / 3001));
    expect(new TextEncoder().encode(r.text).length).toBeLessThanOrEqual(TEXT_MAX_BYTES);
  });

  it("raw values for Copy values only", () => {
    expect(rawValue(num(1234.5, "1.234,50"))).toBe("1234.5");
    expect(rawValue(text("x\ty"))).toBe("x y");
    expect(rawValue(null)).toBe("");
    expect(rawValue({ cell: { value: { kind: "bool", value: true } } } as unknown as CellRef)).toBe("TRUE");
  });

  it("several ranges: A1 list, Excel's one-block copy rule, TSV blocks", () => {
    const r = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol) => ({ firstRow, firstCol, lastRow, lastCol });
    expect(rangesA1([r(0, 0, 2, 1), r(4, 3)])).toBe("A1:B3,D5");
    expect(placeOf("Bảng 1", [r(0, 0, 2, 1), r(4, 3)])).toEqual({ kind: "cell", sheet: "Bảng 1", range: "A1:B3,D5" });
    expect(multiCopyBlock([r(0, 3, 2, 3), r(0, 0, 2, 1)])).toEqual({ rows: [0, 1, 2], cols: [0, 1, 3] });
    expect(multiCopyBlock([r(5, 0, 5, 1), r(1, 0, 2, 1)])).toEqual({ rows: [1, 2, 5], cols: [0, 1] });
    expect(multiCopyBlock([r(0, 0), r(1, 1)])).toBeNull();
    expect(multiCopyBlock([])).toBeNull();
    expect(selectionsTsv(geo(), [r(0, 0), r(1, 0, 1, 1)], all)).toEqual({ text: "0.0\n\n1.0\t1.1", truncated: false });
    expect([rectHas(r(1, 1, 2, 2), 2, 1), rectHas(r(1, 1, 2, 2), 3, 1)]).toEqual([true, false]);
  });
});
