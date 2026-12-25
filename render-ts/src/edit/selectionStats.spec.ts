// Stats of a multi-range selection from the loaded tiles, and the bar's texts.
import { NUMBERS_VI_VN } from "./numberLocale.js";
import { describe, expect, it } from "vitest";
import type { CellRef } from "../grid/cellSource.js";
import type { CellRect } from "../grid/geometry.js";
import { cellCount, DEFAULT_STATS, plainNumber, readShown, statText, tileStats, type StatsGeometry } from "./selectionStats.js";

const rect = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol): CellRect => ({ firstRow, firstCol, lastRow, lastCol });

/** A 10×5 sheet: column B holds 1..10, A1 "x", row 4 hidden; tiles loaded for rows < `loadedRows`. */
function sheet(loadedRows = 100, hiddenRow = 4) {
  const geo = { lastRow: 9, lastCol: 4, rows: { hidden: (r: number) => r === hiddenRow }, cols: { hidden: () => false } } as unknown as StatsGeometry;
  const ref = (value: CellRef["cell"]["value"]) => ({ cell: { value } }) as CellRef;
  const cell = {
    loaded: (row: number) => row < loadedRows,
    at: (row: number, col: number) => (col === 1 ? ref({ kind: "number", value: row + 1 }) : row === 0 && col === 0 ? ref({ kind: "text", value: "x" }) : null),
  };
  return { geo, cell };
}

describe("selection stats", () => {
  it("numbers have the signs of the cells, whatever the language", () => {
    expect(["de", "fr-FR", "en-IN", "en", "vi"].map((l) => plainNumber(1234567.5, l))).toEqual(["1,234,567.5", "1,234,567.5", "1,234,567.5", "1,234,567.5", "1.234.567,5"]);
  });

  it("sums separate cells and ranges, counting text in Count only", () => {
    const { geo, cell } = sheet();
    // A1 (text), B1, B3 and the range B6:B8 (6, 7, 8).
    const s = tileStats(geo, [rect(0, 0), rect(0, 1), rect(2, 1), rect(5, 1, 7, 1)], cell, "vi");
    expect([s.count, s.numericCount, s.sum, s.min, s.max, s.average]).toEqual([6, 5, 25, 1, 8, 5]);
    expect(s.approx).toBe(false);
    expect(statText(s, "sum", "vi")).toBe("25");
    expect(statText(s, "average", "vi")).toBe("5");
  });

  it("leaves hidden rows out and clips whole columns to the data", () => {
    const { geo, cell } = sheet();
    const s = tileStats(geo, [rect(0, 1, 1_048_575, 1)], cell, "en");
    // 1..10 without row 5 (hidden).
    expect([s.numericCount, s.sum]).toEqual([9, 50]);
  });

  it("marks stats ≈ when a cell is not loaded or the cap is reached", () => {
    const { geo, cell } = sheet(3);
    const s = tileStats(geo, [rect(0, 1, 9, 1)], cell, "en");
    expect(s.approx).toBe(true);
    expect(statText(s, "sum", "en")).toBe("≈6");
    const capped = tileStats(sheet().geo, [rect(0, 1, 9, 1)], sheet().cell, "en", 2);
    expect(capped.approx && capped.numericCount === 2).toBe(true);
  });

  it("formats averages in the UI language and shows nothing numeric without numbers", () => {
    const { geo, cell } = sheet();
    const s = tileStats(geo, [rect(0, 1, 1, 1)], cell, "vi");
    expect(statText(s, "average", "vi")).toBe("1,5");
    // The signs of the person, whatever language the page is in.
    expect(statText(s, "average", { language: "en", numbers: NUMBERS_VI_VN })).toBe("1,5");
    const text = tileStats(geo, [rect(0, 0, 3, 0)], cell, "en");
    expect([statText(text, "count", "en"), statText(text, "sum", "en")]).toEqual(["1", null]);
  });

  it("counts cells over ranges and remembers the owner's pick", () => {
    expect(cellCount([rect(0, 0, 1, 1), rect(5, 5)])).toBe(5);
    expect(readShown(null)).toEqual(DEFAULT_STATS);
    expect(readShown("not json")).toEqual(DEFAULT_STATS);
    expect(readShown('["max","sum"]')).toEqual(["sum", "max"]);
  });
});
