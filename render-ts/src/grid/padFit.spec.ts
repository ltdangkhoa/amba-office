// `_x` and `?` blanks (tile section 10): laid out as wide as their characters, as Excel does,
// so accounting cells keep Excel's gaps and right edges.
import { describe, expect, it } from "vitest";
import { decodeTile, type TilePad } from "./tileCodec.js";
import { encodeTile } from "./tileEncoder.testkit.js";
import { fakeWorkbook, recordingContext } from "./canvasTestKit.testkit.js";
import { CELL_PAD, fitCellWidth, innerWidth } from "./cellFit.js";
import { tileCellSource } from "./cellSource.js";
import { SheetGeometry } from "./geometry.js";
import { LIGHT_PALETTE } from "./paintCells.js";
import { paintFrame } from "./paintGrid.js";
import { colWidthPx } from "./sheetLayout.js";
import { expandFill, fitsWidth, MeasureCache, paddedWidth, shiftPads, validPads } from "./textLayout.js";

/** Carlito (Calibri's metrics) advances in font units (2048 per em) at 14.67 px. */
const UNITS: Record<string, number> = { " ": 463, "-": 627, ",": 511, "#": 1020, "(": 621, ")": 621 };
const PX = 14.6667 / 2048;
const raw = (t: string) => [...t].reduce((w, c) => w + (/[0-9]/.test(c) ? 1038 : (UNITS[c] ?? 1038)) * PX, 0);
const FONT = "14.67px \"Calibri\"";

function measurer(dpr: number) {
  const { ctx } = recordingContext();
  ctx.measureText = (t: string) => ({ width: raw(t) }) as TextMetrics;
  const m = new MeasureCache(ctx, 1_000_000, true);
  m.setDpr(dpr);
  return m;
}

const ZERO: TilePad[] = [{ at: 0, ch: "(" }, { at: 2, ch: "0" }, { at: 3, ch: "0" }, { at: 4, ch: ")" }];
const POS: TilePad[] = [{ at: 0, ch: "(" }, { at: 8, ch: ")" }];

/** Paints one Calibri 11 accounting cell (fill at 1) in column A; returns the text calls and geometry. */
function paintCell(chars: number, dpr: number, value: number, text: string, pads?: TilePad[]) {
  const sheet = {
    name: "S",
    layout: { cols: [{ first: 0, last: 0, size: chars, hidden: false }] },
    cells: [{ row: 0, col: 0, value, text, style: 1, fill: { at: 1, ch: " " }, ...(pads ? { pads } : {}) }],
    styles: [{}, { fontName: "Calibri", fontSize: 11 }],
  };
  const wb = fakeWorkbook([sheet]);
  const geo = SheetGeometry.fromLayout(wb.layout("S"));
  const tile = decodeTile(wb.tile("S", 0, 0, 10, 5));
  const { ctx, calls } = recordingContext();
  ctx.measureText = (t: string) => ({ width: raw(t) }) as TextMetrics;
  const measure = new MeasureCache(ctx, 50_000, true);
  measure.setDpr(dpr);
  paintFrame(ctx, {
    geo,
    view: { width: 400, height: 100, scrollLeft: 0, scrollTop: 0 },
    dpr,
    source: tileCellSource((r, c) => (r < 10 && c < 5 ? tile : undefined), 5),
    measure,
    palette: LIGHT_PALETTE,
  });
  const texts = calls.filter((c) => c.op === "fillText" && String(c.font).includes("Calibri"));
  return { texts, geo, measure };
}

/** Right edge of the last glyph `g` drawn, in canvas pixels. */
function rightOf(r: ReturnType<typeof paintCell>, g: string): number {
  const call = r.texts.filter((c) => String(c.args[0]).includes(g)).at(-1)!;
  const t = String(call.args[0]);
  return Number(call.args[1]) + r.measure.width(FONT, t.slice(0, t.lastIndexOf(g) + 1));
}

describe("pad-aware width", () => {
  it('" -   " with its pads is 26 px at dpr 1 (4 + 4 + 7 + 7 + 4), 16 px without', () => {
    const m = measurer(1);
    expect(m.width(FONT, " -   ")).toBe(16);
    expect(paddedWidth(m, FONT, " -   ", ZERO)).toBe(26);
    expect(m.excelWidth(FONT, " -   ")).toBe(16);
  });

  it("validPads drops pads not on a placeholder space; shiftPads follows an expanded fill", () => {
    expect(validPads(" -   ", ZERO)).toEqual(ZERO);
    expect(validPads("x-   ", ZERO)).toEqual(ZERO.slice(1));
    expect(validPads("ab", ZERO)).toBeNull();
    expect(validPads("a", undefined)).toBeNull();
    expect(shiftPads(ZERO, 1, 3)).toEqual([{ at: 0, ch: "(" }, { at: 5, ch: "0" }, { at: 6, ch: "0" }, { at: 7, ch: ")" }]);
  });

  it("expandFill leaves room for the pads", () => {
    const m = measurer(1);
    const room = innerWidth(colWidthPx(9)); // 58
    const t = expandFill(m, FONT, " -   ", { at: 1, ch: " " }, room, ZERO);
    // 26 px of text with pads: 32 px of fill at 3 px a space, 10 spaces.
    expect(t.length).toBe(5 + 10);
    expect(paddedWidth(m, FONT, t, shiftPads(ZERO, 1, 10))).toBeLessThanOrEqual(room);
  });

  it("100,198 at width 9.0 still fits at dpr 1 and 2 with its pads", () => {
    for (const dpr of [1, 2]) {
      const m = measurer(dpr);
      const room = innerWidth(fitCellWidth(colWidthPx(9), 9, dpr));
      expect(fitsWidth(m, FONT, " 100,198 ", room, undefined, POS)).toBe(true);
      const r = paintCell(9, dpr, 100197.6, " 100,198 ", POS);
      const shown = r.texts.map((c) => String(c.args[0])).join("");
      expect(shown).toContain("100,198");
      expect(shown).not.toContain("#");
    }
  });
});

describe("right edge as in Excel", () => {
  it("the `_)` gap is as wide as `)`: the zero's dash ends 18 px before the padding", () => {
    const r = paintCell(9, 1, 0, " -   ", ZERO);
    const limit = r.geo.headerW + colWidthPx(9) - 1 - CELL_PAD;
    expect(rightOf(r, "-")).toBeCloseTo(limit - 18, 6); // 7 + 7 + 4
    const old = paintCell(9, 1, 0, " -   ");
    expect(rightOf(old, "-")).toBeCloseTo(limit - 9, 6); // three 3 px spaces
  });

  it("a positive number ends one `)` (4 px) before the padding; the `_(` blank draws nothing", () => {
    const r = paintCell(9, 1, 100197.6, " 100,198 ", POS);
    const limit = r.geo.headerW + colWidthPx(9) - 1 - CELL_PAD;
    expect(rightOf(r, "8")).toBeCloseTo(limit - 4, 6);
    for (const c of r.texts) expect(String(c.args[0])).not.toMatch(/[()]/);
  });
});

describe("tile section 10", () => {
  const base = { row0: 0, col0: 0, rowCount: 2, colCount: 2 };
  it("round-trips the pads of each cell", () => {
    const t = decodeTile(
      encodeTile({
        ...base,
        styles: [{}],
        cells: [
          { row: 0, col: 0, value: 0, text: " -   ", fill: { at: 1, ch: " " }, pads: ZERO },
          { row: 1, col: 1, value: 5, text: "5" },
        ],
      }),
    );
    expect(t.cells[0].pads).toEqual(ZERO);
    expect(t.cells[1].pads).toBeUndefined();
  });

  it("a tile without pads has no section 10 and keeps its old bytes", () => {
    const cells = [{ row: 0, col: 0, value: 1234.5, text: "1,234.50" }];
    const a = new Uint8Array(encodeTile({ ...base, styles: [{}], cells }));
    const b = new Uint8Array(encodeTile({ ...base, styles: [{}], cells: cells.map((c) => ({ ...c, pads: [] })) }));
    expect(b).toEqual(a);
    expect(decodeTile(a).cells[0].pads).toBeUndefined();
  });
});
