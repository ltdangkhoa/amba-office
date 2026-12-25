// Specs run against the package's own modules (`.js` imports).
/**
 * Accounting numbers in Excel's bestFit columns: Calibri 11 measured with
 * Carlito's advances (Calibri's), the grid on a Retina screen (glyphs snapped to half pixels).
 * Excel saves bestFit widths for its whole-pixel layout (7 px digits), so a 7-digit number sits
 * exactly at the edge or past it by the screen's layout; it must still show, as in Excel, and a
 * width AutoFit picks must never show `####`.
 */
import { describe, expect, it } from "vitest";
import { autofitColPx, storedColWidth } from "../edit/resize.js";
import { decodeTile, type TileStyle } from "./tileCodec.js";
import { tileCellSource } from "./cellSource.js";
import { fakeWorkbook, recordingContext, type DrawCall, type FakeSheet } from "./canvasTestKit.testkit.js";
import { SheetGeometry } from "./geometry.js";
import { autofitRef, autofitTextWidth, LIGHT_PALETTE } from "./paintCells.js";
import { paintFrame } from "./paintGrid.js";
import { fontFor, MeasureCache } from "./textLayout.js";
import type { EncCell } from "./tileEncoder.testkit.js";

/** Carlito advances (units per 2048 em). */
const UNITS: Record<string, number> = { ",": 511, " ": 463, "(": 621, ")": 621, "#": 1020, "-": 627, ".": 517 };
const advance = (ch: string) => (/\d/.test(ch) ? 1038 : (UNITS[ch] ?? 1000));

function carlitoContext() {
  const rec = recordingContext();
  const ctx = rec.ctx as unknown as { font: string; measureText(t: string): { width: number } };
  ctx.measureText = (t: string) => {
    const px = Number(/(\d+(?:\.\d+)?)px/.exec(ctx.font)?.[1] ?? 14.67);
    return { width: [...t].reduce((w, c) => w + (advance(c) / 2048) * px, 0) };
  };
  return rec;
}

const CALIBRI: Partial<TileStyle> = { fontName: "Calibri", fontSize: 11 };
const FONT = fontFor({ fontName: "Calibri", fontSize: 11, bold: false, italic: false });

/**
 * `_(* #,##0_);_(* \(#,##0\);_(* "-"??_);_(@_)` as the engine renders it: `_x` a space, the
 * `* ` fill after the first. With `pads`, the blanks carry their characters as the crate's
 * tile section 10 does (numfmt pads): `(` first, `0 0 )` after a zero's dash, `)` last.
 */
function acc(row: number, col: number, v: number, pads = false): EncCell {
  const body = v === 0 ? "-   " : `${Math.round(v).toLocaleString("en-US")} `;
  const text = ` ${body}`;
  const end = text.length - 1;
  const p = v === 0 ? [{ at: 0, ch: "(" }, { at: 2, ch: "0" }, { at: 3, ch: "0" }, { at: 4, ch: ")" }] : [{ at: 0, ch: "(" }, { at: end, ch: ")" }];
  return { row, col, value: v, text, style: 1, fill: { at: 1, ch: " " }, ...(pads ? { pads: p } : {}) };
}

/** Strings drawn; Excel-pen glyphs and fill runs come one by one, so `-` is its own string. */
const drawn = (calls: DrawCall[]) => calls.filter((c) => c.op === "fillText").map((c) => String(c.args[0]));

function paint(sheet: FakeSheet, dpr: number) {
  const wb = fakeWorkbook([sheet]);
  const geo = SheetGeometry.fromLayout(wb.layout(sheet.name));
  const { ctx, calls } = carlitoContext();
  const measure = new MeasureCache(ctx, 50_000, true);
  measure.setDpr(dpr);
  const tile = decodeTile(wb.tile(sheet.name, 0, 0, 20, 12));
  const source = tileCellSource((r, c) => (r < 20 && c < 12 ? tile : undefined), 12);
  paintFrame(ctx, { geo, view: { width: 1600, height: 400, scrollLeft: 0, scrollTop: 0 }, dpr, source, measure, palette: LIGHT_PALETTE });
  return { calls, geo, measure, source };
}

/** Widths Excel saved for the pivot (bestFit), and values from it. */
const COLS = [
  { col: 1, width: 15.26953125, values: [872504.97, 607013.17] },
  { col: 2, width: 9.00390625, values: [100197.615, 807952.4] },
  { col: 3, width: 8.7109375, values: [600390.78, 431238.49] },
  { col: 4, width: 10.1796875, values: [1008948.13] },
  { col: 5, width: 10.1796875, values: [1429011.98] },
  { col: 6, width: 10.1796875, values: [1318656.54] },
  { col: 7, width: 8.6328125, values: [196864.11] },
  { col: 8, width: 10.140625, values: [1008948.13] },
  // A zero in a narrow accounting column draws "-" (the format's third section).
  { col: 9, width: 7.453125, values: [0] },
  // At device ratio 1.8 (2x at 90 %) the fill of a zero once summed to inner + 1e-14 and hashed.
  { col: 10, width: 9.0, values: [0] },
];

function pivot(): FakeSheet {
  const cells: EncCell[] = [];
  for (const c of COLS) c.values.forEach((v, i) => cells.push(acc(i, c.col, v)));
  return {
    name: "Pivot",
    cells,
    styles: [{}, CALIBRI],
    layout: { maxDigitWidth: 7, cols: COLS.map((c) => ({ first: c.col, last: c.col, size: c.width, hidden: false })) },
  };
}

describe("accounting numbers in Excel's bestFit widths", () => {
  for (const dpr of [1, 1.8, 2, 2.2]) {
    it(`show their digits, not ####, at device ratio ${dpr}`, () => {
      const t = drawn(paint(pivot(), dpr).calls);
      expect(t.filter((s) => s.includes("#"))).toEqual([]);
      const all = t.join("");
      for (const d of ["1,008,948", "100,198", "807,952", "196,864", "1,429,012"]) expect(all.replace(/\s/g, "")).toContain(d.replace(/,/g, ","));
      expect(t.filter((s) => s.trim() === "-")).toHaveLength(2);
    });
  }

  it("a number past the screen's room is drawn glyph by glyph on whole pixels, inside the padding", () => {
    const one = (v: number, size: number, dpr: number) => {
      const sheet: FakeSheet = { name: "S", cells: [acc(0, 0, v)], styles: [{}, CALIBRI], layout: { maxDigitWidth: 7, cols: [{ first: 0, last: 0, size, hidden: false }] } };
      const r = paint(sheet, dpr);
      return { ...r, text: r.calls.filter((c) => c.op === "fillText" && String(c.font).includes("Calibri")) };
    };
    // 66.5 px at half pixels, 63 px by Excel's widths, in 66 px of room.
    const tight = one(1008948.13, 10.140625, 2);
    expect(tight.text.map((c) => c.args[0])).toEqual([..."1,008,948"]);
    const x = tight.text.map((c) => Number(c.args[1]));
    expect(x.slice(1).map((v, i) => v - x[i])).toEqual([7, 4, 7, 7, 7, 4, 7, 7]);
    // The last digit and the blank after it (3 px) end at the padding.
    expect(x[8] + 7 + 3).toBe(tight.geo.headerW + tight.geo.cols.size(0) - 1 - 2);
    // With room at the screen's own widths the runs are drawn as they were.
    expect(one(1008948.13, 14, 2).text.map((c) => c.args[0]).join("")).toContain("1,008,948");
    expect(one(1008948.13, 14, 2).text.length).toBeLessThan(9);
  });

  it("a number too wide for Excel too still shows ####", () => {
    const sheet: FakeSheet = { name: "S", cells: [acc(0, 0, 123456789)], styles: [{}, CALIBRI], layout: { maxDigitWidth: 7, cols: [{ first: 0, last: 0, size: 8.43, hidden: false }] } };
    expect(drawn(paint(sheet, 2).calls).some((s) => /^#+$/.test(s))).toBe(true);
  });
});

describe("AutoFit widths never show ####", () => {
  const values = [1008948.13, 100197.615, 6234328.9, 196864.11, 0, 12, 99999999.4];
  for (const dpr of [1, 1.5, 1.8, 2, 2.2]) {
    it(`a fitted column holds its number at device ratio ${dpr}`, () => {
      for (const v of values) {
        const base: FakeSheet = { name: "S", cells: [acc(0, 0, v)], styles: [{}, CALIBRI], layout: { maxDigitWidth: 7 } };
        const { source, measure } = paint(base, dpr);
        const geo = { mergeAt: () => null };
        const px = autofitColPx({ col: 0, r0: 0, r1: 0, source, geo, showFormulas: false, textWidth: (s, t) => autofitTextWidth(measure, fontFor(s), t) });
        expect(px).not.toBeNull();
        const width = storedColWidth(px!, 7);
        const fitted = paint({ ...base, layout: { maxDigitWidth: 7, cols: [{ first: 0, last: 0, size: width, hidden: false }] } }, dpr);
        expect(drawn(fitted.calls).filter((s) => s.includes("#")), `${v} at ${width}`).toEqual([]);
      }
    });
  }

  it("measures the wider of Excel's and the screen's layout", () => {
    const { measure } = paint({ name: "S", cells: [] }, 2);
    const text = " 1,008,948 ";
    expect(measure.excelWidth(FONT, text)).toBe(63);
    expect(measure.width(FONT, text)).toBe(66.5);
    expect(autofitTextWidth(measure, FONT, text)).toBe(66.5);
  });
});

describe("accounting blanks at their characters' widths (numfmt pads)", () => {
  const sheet = (cells: EncCell[], width: number): FakeSheet => ({
    name: "S",
    cells,
    styles: [{}, CALIBRI],
    layout: { maxDigitWidth: 7, cols: [{ first: 0, last: 0, size: width, hidden: false }] },
  });
  /** Right edge of the dash drawn in `calls` (runs are snapped, so a prefix's width is its offset). */
  function dashRight(calls: DrawCall[], measure: MeasureCache): number {
    const c = calls.find((d) => d.op === "fillText" && String(d.args[0]).includes("-"))!;
    const run = String(c.args[0]);
    return Number(c.args[1]) + measure.width(FONT, run.slice(0, run.indexOf("-") + 1));
  }

  for (const dpr of [1, 2]) {
    it(`a zero in a 7.45-ch column still shows "-", 9 px further left, at device ratio ${dpr}`, () => {
      const padded = paint(sheet([acc(0, 0, 0, true)], 7.453125), dpr);
      const plain = paint(sheet([acc(0, 0, 0)], 7.453125), dpr);
      const t = drawn(padded.calls);
      expect(t.filter((s) => s.includes("#"))).toEqual([]);
      expect(t.filter((s) => s.trim() === "-")).toHaveLength(1);
      // Blanks of `0 0 )` (7 + 7 + 4 px) instead of three spaces (3 + 3 + 3 px at whole pixels).
      expect(dashRight(plain.calls, plain.measure) - dashRight(padded.calls, padded.measure)).toBeCloseTo(9, 0);
    });

    it(`100,198 still fits at width 9.0 with its pads, without ( or ) ink, at device ratio ${dpr}`, () => {
      const t = drawn(paint(sheet([acc(0, 0, 100197.615, true)], 9.0), dpr).calls);
      expect(t.filter((s) => s.includes("#"))).toEqual([]);
      expect(t.join("").replace(/\s/g, "")).toContain("100,198");
      expect(t.filter((s) => /[()]/.test(s))).toEqual([]);
    });
  }

  it("a number its pads push past Excel's width shows ####", () => {
    // 7 digits fill this column by Excel's layout without pads; `(` and `)` add 2 × (4 − 3) px.
    const v = 1008948.13;
    const { source, measure } = paint(sheet([acc(0, 0, v)], 1), 1);
    const px = autofitColPx({ col: 0, r0: 0, r1: 0, source, geo: { mergeAt: () => null }, showFormulas: false, textWidth: (s, t) => autofitTextWidth(measure, fontFor(s), t) });
    const width = storedColWidth(px!, 7);
    expect(drawn(paint(sheet([acc(0, 0, v)], width), 1).calls).some((s) => s.includes("#"))).toBe(false);
    expect(drawn(paint(sheet([acc(0, 0, v, true)], width), 1).calls).some((s) => /^#+$/.test(s))).toBe(true);
  });

  for (const dpr of [1, 1.8, 2]) {
    it(`AutoFit measures the pads as the painter does at device ratio ${dpr}`, () => {
      for (const v of [0, 100197.615, 1008948.13, 12]) {
        const base = sheet([acc(0, 0, v, true)], 20);
        const { source, measure } = paint(base, dpr);
        const ref = source.cellAt(0, 0)!;
        const shown = autofitRef(ref)!.cell.text!;
        expect(shown.length).toBe(ref.cell.text!.length);
        expect(shown.startsWith("(") && shown.endsWith(")")).toBe(true);
        const px = autofitColPx({ col: 0, r0: 0, r1: 0, source: { cellAt: (r, c) => autofitRef(source.cellAt(r, c)) }, geo: { mergeAt: () => null }, showFormulas: false, textWidth: (s, t) => autofitTextWidth(measure, fontFor(s), t) });
        const width = storedColWidth(px!, 7);
        const t = drawn(paint(sheet([acc(0, 0, v, true)], width), dpr).calls);
        expect(t.filter((s) => s.includes("#")), `${v} at ${width}`).toEqual([]);
      }
    });
  }
});
