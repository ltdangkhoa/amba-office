// `####` only when a number really does not fit: a `*x` fill never tips a cell over by float
// error at a fractional screen ratio, and a number fits by Excel's whole-pixel widths too.
import { describe, expect, it } from "vitest";
import { decodeTile } from "./tileCodec.js";
import { fakeWorkbook, recordingContext } from "./canvasTestKit.testkit.js";
import { fitCellWidth, innerWidth } from "./cellFit.js";
import { tileCellSource } from "./cellSource.js";
import { SheetGeometry } from "./geometry.js";
import { LIGHT_PALETTE } from "./paintCells.js";
import { paintFrame } from "./paintGrid.js";
import { colWidthPx } from "./sheetLayout.js";
import { expandFill, FIT_EPS, fitsWidth, MeasureCache } from "./textLayout.js";

/** Carlito (Calibri's metrics) advances in font units (2048 per em) at 14.67 px. */
const UNITS: Record<string, number> = { " ": 463, "-": 627, ",": 511, "#": 1020, "(": 621, ")": 621 };
const PX = 14.6667 / 2048;
const raw = (t: string) => [...t].reduce((w, c) => w + (/[0-9]/.test(c) ? 1038 : (UNITS[c] ?? 1038)) * PX, 0);

function measurer(dpr: number) {
  const { ctx } = recordingContext();
  ctx.measureText = (t: string) => ({ width: raw(t) }) as TextMetrics;
  const m = new MeasureCache(ctx, 1_000_000, true);
  m.setDpr(dpr);
  return m;
}

/** Paints one Calibri 11 cell in column A of `chars` width at `dpr`; returns its painted text. */
function paintCell(chars: number, dpr: number, value: number, text: string, fill: { at: number; ch: string } | null = { at: 1, ch: " " }): string {
  const sheet = {
    name: "S",
    layout: { cols: [{ first: 0, last: 0, size: chars, hidden: false }] },
    cells: [{ row: 0, col: 0, value, text, style: 1, ...(fill ? { fill } : {}) }],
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
  return calls
    .filter((c) => c.op === "fillText" && String(c.font).includes("Calibri"))
    .map((c) => String(c.args[0]))
    .join("");
}

const inner = (chars: number, dpr: number) => innerWidth(fitCellWidth(colWidthPx(chars), chars, dpr));

describe("#### and the *x fill", () => {
  it("an accounting zero with an exact fill at dpr 1.8 shows its dash", () => {
    // Width 9.0 at Retina x 90 %: the fill used to overshoot the room by 7e-15.
    const shown = paintCell(9, 1.8, 0, " -   ");
    expect(shown).toContain("-");
    expect(shown).not.toContain("#");
  });

  it("no fill-formatted number hashes when its text without the fill fits (sweep)", () => {
    const values: Array<[number, string]> = [
      [0, " -   "],
      [100197.6, " 100,198 "],
      [1008948, " 1,008,948 "],
    ];
    for (const dpr of [1, 1.25, 1.5, 1.75, 1.8, 2, 2.2, 2.4, 3]) {
      const m = measurer(dpr);
      for (let w100 = 500; w100 <= 2000; w100 += 5) {
        const chars = w100 / 100;
        for (const [value, text] of values) {
          if (!fitsWidth(m, "14.67px \"Calibri\"", text, inner(chars, dpr))) continue;
          const shown = paintCell(chars, dpr, value, text);
          if (shown.includes("#")) throw new Error(`${text} hashed at dpr ${dpr}, width ${chars}`);
        }
      }
    }
  });

  it("expandFill never makes a fitting text wider than the room and takes the exact quotient", () => {
    const f = "14.67px \"Calibri\"";
    for (const dpr of [1, 1.25, 1.5, 1.75, 1.8, 2, 2.2, 2.4, 3]) {
      const m = measurer(dpr);
      for (let w100 = 300; w100 <= 2000; w100 += 5) {
        const room = inner(w100 / 100, dpr);
        if (m.width(f, " -   ") > room) continue;
        const t = expandFill(m, f, " -   ", { at: 1, ch: " " }, room);
        expect(m.width(f, t)).toBeLessThanOrEqual(room + FIT_EPS);
      }
    }
    // An exact multiple keeps its last character: 12 spaces at width 9.0, dpr 1.8.
    const m = measurer(1.8);
    expect(expandFill(m, f, " -   ", { at: 1, ch: " " }, inner(9, 1.8)).length).toBe(5 + 12);
  });
});

describe("number fit by Excel's rule", () => {
  it("1,008,948 fits a 71 px column at dpr 2 (63 px in Excel's widths, 66.5 at half pixels)", () => {
    expect(colWidthPx(10.140625)).toBe(71);
    const shown = paintCell(10.140625, 2, 1008948, " 1,008,948 ");
    expect(shown).toContain("1,008,948");
    expect(shown).not.toContain("#");
  });

  it("a number too wide in both widths still hashes at every dpr", () => {
    for (const dpr of [1, 1.25, 1.5, 1.8, 2, 3]) {
      const shown = paintCell(10.140625, dpr, 100894800, " 100,894,800 ", null);
      expect(shown).toMatch(/^#+$/);
    }
  });
});
