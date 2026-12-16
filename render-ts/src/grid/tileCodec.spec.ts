// Copy of the AMBA app spec `src/components/spreadsheet/tileCodec.spec.ts` at commit 71782aa38, adapted to
// the package copies (`.js` imports; no formula view, tile client, charts or AMBA marks).
import { existsSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { CELL_CF, CELL_FILL, decodeTile, rgbaToCss, TILE_FLAG_FROZEN, TILE_FLAG_GRIDLINES } from "./tileCodec.js";
import { encodeTile } from "./tileEncoder.testkit.js";

/** Written by the Rust test `xlsx::tile_codec::tests::golden_tile_matches_the_fixture`. */
const GOLDEN = resolve(import.meta.dirname, "../../../tests/fixtures/tile_v1.bin");

describe("tile codec (TASK-752)", () => {
  it("decodes the golden tile encoded by the Rust crate", () => {
    const t = decodeTile(readFileSync(GOLDEN));
    expect([t.version, t.sheet, t.row0, t.col0, t.rowCount, t.colCount]).toEqual([1, 0, 0, 0, 6, 5]);
    expect(t.flags).toBe(TILE_FLAG_GRIDLINES | TILE_FLAG_FROZEN);
    expect([t.frozenRows, t.frozenCols]).toEqual([1, 0]);
    const cell = (r: number, c: number) => t.cells.find((x) => x.row === r && x.col === c)!;
    const style = (r: number, c: number) => t.styles[cell(r, c).style];

    expect(cell(0, 0).value).toEqual({ kind: "text", value: "Tên" });
    expect(style(0, 0).bold).toBe(true);
    expect(rgbaToCss(style(0, 0).fill!)).toBe("#FFFF00");
    expect(style(0, 0).borders[2].style).toBe("thin");
    expect(rgbaToCss(style(0, 0).borders[2].color!)).toBe("#1F4E79");
    expect(style(0, 1).hAlign).toBe("center");

    const b2 = cell(1, 1);
    expect(b2.value).toEqual({ kind: "number", value: 1234.5 });
    expect(b2.text).toBe("1.234,50");
    expect(b2.align).toBe("right");
    expect(b2.flags & CELL_CF).toBeTruthy();
    expect(rgbaToCss(style(1, 1).fontColor!)).toBe("#C00000");
    expect(cell(2, 1).text).toBe("-42");
    expect(rgbaToCss(cell(2, 1).color!)).toBe("#FF0000");
    expect(cell(1, 2).text).toBe("15/03/2023");
    expect(cell(1, 3)).toMatchObject({ value: { kind: "bool", value: true }, text: "TRUE", align: "center" });
    expect(cell(2, 2).formula).toBe("B2*2");
    expect(style(2, 3)).toMatchObject({ fontName: "Arial", fontSize: 9, wrap: true, italic: true });

    expect(t.merges).toEqual([{ firstRow: 4, firstCol: 0, lastRow: 4, lastCol: 2 }]);
    expect(t.rowHeights[1]).toBe(30);
    expect(t.hiddenRows).toEqual([false, false, false, true, false, false]);
    expect(t.hiddenCols).toEqual([false, false, false, false, true]);
    expect(t.colWidths[1]).toBeCloseTo(20.71, 2);
  });

  it("round-trips the TypeScript encoder, including a *x fill (TASK-753)", () => {
    const t = decodeTile(
      encodeTile({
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
    );
    expect(t.cells[0]).toMatchObject({ row: 10, col: 2, text: "₫1,234", fill: { at: 1, ch: " " }, align: "right" });
    expect(t.cells[0].flags & CELL_FILL).toBeTruthy();
    expect(t.cells[1]).toMatchObject({ row: 12, col: 3, formula: "SUM(A1:A2)", fill: null });
    expect(t.styles[1]).toMatchObject({ bold: true, fill: 0xffc7ceff });
    expect(t.styles[1].borders.map((b) => b.style)).toEqual(["double", "none", "thin", "none"]);
    expect(t.hiddenRows).toEqual([false, true, false]);
    expect(t.merges).toHaveLength(1);
  });

  it("marks the cells AMBA computed (section 7, TASK-879)", () => {
    const t = decodeTile(
      encodeTile({
        row0: 0,
        col0: 0,
        rowCount: 3,
        colCount: 3,
        cells: [
          { row: 1, col: 0, value: "01/2023" },
          { row: 1, col: 1, value: 3500, formula: "SUMPRODUCT(1)", amba: "" },
          { row: 2, col: 1, value: { error: "#AMBA?" }, formula: "XLOOKUP(A2,A1:A3,B1:B3)", amba: "unsupported function XLOOKUP" },
        ],
      }),
    );
    expect(t.cells[0].amba).toBeUndefined();
    expect(t.cells[1].amba).toEqual({ note: null });
    expect(t.cells[2].amba).toEqual({ note: "unsupported function XLOOKUP" });
    expect(t.cells[2].value).toEqual({ kind: "error", value: "#AMBA?" });
  });

  it("rejects foreign bytes, newer versions and truncated tiles", () => {
    const bytes = new Uint8Array(readFileSync(GOLDEN));
    expect(() => decodeTile(new Uint8Array([1, 2, 3, 4]))).toThrow(/magic/);
    const newer = bytes.slice();
    newer[4] = 2;
    expect(() => decodeTile(newer)).toThrow(/version/);
    expect(() => decodeTile(bytes.slice(0, bytes.length - 1))).toThrow();
  });

  // Rough decode timing on the 200 × 30 bench tile written by the ignored Rust bench
  // (`cargo test --release -p amba-office tile_bench -- --ignored`); skipped without it.
  const bench = join(tmpdir(), "amba-tile-bench.bin");
  it.skipIf(!existsSync(bench))("decodes the bench tile quickly", () => {
    const bytes = new Uint8Array(readFileSync(bench));
    decodeTile(bytes);
    const n = 50;
    const t0 = performance.now();
    let cells = 0;
    for (let i = 0; i < n; i++) cells = decodeTile(bytes).cells.length;
    const each = (performance.now() - t0) / n;
    process.stderr.write(`tile decode bench: ${bytes.length} bytes, ${cells} cells, ${each.toFixed(3)} ms per tile\n`);
    expect(each).toBeLessThan(50);
  });
});
