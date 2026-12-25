// Specs run against the package's own modules (`.js` imports; no formula view, tile client, charts or host-computed marks).
import { existsSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { CELL_CF, CELL_FILL, decodeTile, rgbaToCss, TILE_FLAG_FROZEN, TILE_FLAG_GRIDLINES } from "./tileCodec.js";
import { encodeTile } from "./tileEncoder.testkit.js";

/** Written by the Rust test `xlsx::tile_codec::tests::golden_tile_matches_the_fixture`. */
const GOLDEN = resolve(import.meta.dirname, "../../../tests/fixtures/tile_v1.bin");

describe("tile codec", () => {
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

  it("round-trips the TypeScript encoder, including a *x fill", () => {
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

  it("marks the cells the crate computed (section 7)", () => {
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

  describe("blanks of `_x` and `?` (section 10, numfmt pads)", () => {
    const ACC = { row: 0, col: 0, value: 0, text: " -   ", fill: { at: 1, ch: " " } };
    const POS = { row: 1, col: 0, value: 100197.6, text: " 100,198 ", fill: { at: 1, ch: " " } };
    const tile = (cells: Parameters<typeof encodeTile>[0]["cells"]) => encodeTile({ row0: 0, col0: 0, rowCount: 2, colCount: 1, cells });

    it("decodes a tile without section 10: no cell has pads", () => {
      const golden = decodeTile(new Uint8Array(readFileSync(GOLDEN)));
      expect(golden.cells.some((c) => c.pads)).toBe(false);
      const t = decodeTile(tile([ACC, POS]));
      expect(t.cells.map((c) => c.pads)).toEqual([undefined, undefined]);
    });

    it("decodes section 10 written by hand after empty sections 7–9", () => {
      // Section 10 as the crate writes it: u32 n; per cell u32 row, u32 col, u8 k, k × (u32 at, u32 code point).
      const pads: Array<[number, number, Array<[number, string]>]> = [
        [0, 0, [[0, "("], [2, "0"], [3, "0"], [4, ")"]]],
        [1, 0, [[0, "("], [8, ")"]]],
      ];
      const tail: number[] = [];
      const u32 = (v: number) => tail.push(v & 0xff, (v >>> 8) & 0xff, (v >>> 16) & 0xff, v >>> 24);
      u32(0); // section 7: no computed cells
      u32(0); // section 8: no patterns
      u32(0); // section 9: no graphics
      u32(pads.length);
      for (const [r, c, ps] of pads) {
        u32(r);
        u32(c);
        tail.push(ps.length);
        for (const [at, ch] of ps) (u32(at), u32(ch.codePointAt(0)!));
      }
      const head = new Uint8Array(tile([ACC, POS]));
      const bytes = new Uint8Array(head.length + tail.length);
      bytes.set(head);
      bytes.set(tail, head.length);
      const t = decodeTile(bytes);
      expect(t.cells[0].pads).toEqual([{ at: 0, ch: "(" }, { at: 2, ch: "0" }, { at: 3, ch: "0" }, { at: 4, ch: ")" }]);
      expect(t.cells[1].pads).toEqual([{ at: 0, ch: "(" }, { at: 8, ch: ")" }]);
      expect(t.cells[0].text).toBe(" -   ");
      // Anything after section 10 is still an error.
      const extra = new Uint8Array(bytes.length + 1);
      extra.set(bytes);
      expect(() => decodeTile(extra)).toThrow(/trailing bytes/);
    });

    it("round-trips pads through the TypeScript encoder", () => {
      const zero = [{ at: 0, ch: "(" }, { at: 2, ch: "0" }, { at: 3, ch: "0" }, { at: 4, ch: ")" }];
      const pos = [{ at: 0, ch: "(" }, { at: 8, ch: ")" }];
      const t = decodeTile(tile([{ ...ACC, pads: zero }, { ...POS, pads: pos }]));
      expect(t.cells[0]).toMatchObject({ text: " -   ", fill: { at: 1, ch: " " }, pads: zero });
      expect(t.cells[1]).toMatchObject({ text: " 100,198 ", pads: pos });
      // Without pads the encoder writes no section 10 (nor empty sections 7–9).
      expect(tile([ACC, POS]).byteLength).toBe(tile([{ ...ACC, pads: [] }, POS]).byteLength);
    });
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
