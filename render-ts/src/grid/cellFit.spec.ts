// Copy of the AMBA app spec `src/components/spreadsheet/canvas/cellFit.spec.ts` at commit 71782aa38, adapted to
// the package copies (`.js` imports; no formula view, tile client, charts or AMBA marks).
// TASK-788: the grid's `###` threshold and text positions match ONLYOFFICE. The widths below
// are where ONLYOFFICE (x2t, `pnpm run fidelity:grid-fit`) first shows each value; one
// pixel narrower it prints `###`. Advances are the bundled stand-ins' (and Arial's / Times New
// Roman's, which have the same metrics) at the grid's font sizes, measured with canvas.
import { describe, expect, it } from "vitest";
import { decodeTile } from "./tileCodec.js";
import { recordingContext, fakeWorkbook, type DrawCall } from "./canvasTestKit.testkit.js";
import { CELL_PAD, clusters, innerWidth, snappedRuns, snappedWidth, textLeft } from "./cellFit.js";
import { tileCellSource } from "./cellSource.js";
import { SheetGeometry } from "./geometry.js";
import { LIGHT_PALETTE } from "./paintCells.js";
import { paintFrame } from "./paintGrid.js";
import { MeasureCache } from "./textLayout.js";

const DIGITS = (w: number) => Object.fromEntries([..."0123456789"].map((d) => [d, w]));
const ADVANCES: Record<string, Record<string, number>> = {
  Calibri: { ...DIGITS(7.4283), "#": 7.2995, ",": 3.6569, ".": 3.6998, "/": 5.6607, " ": 3.3134, T: 7.1421, h: 7.7003, "á": 7.0204, n: 7.7003, g: 6.8987, G: 9.246, i: 3.3635, "ê": 7.2923 },
  Arial: { ...DIGITS(7.4125), "#": 7.4125, ",": 3.703, ".": 3.703, "/": 3.703, " ": 3.703, T: 8.1414, h: 7.4125, "á": 7.4125, n: 7.4125, g: 7.4125, G: 10.3671, i: 2.9611, "ê": 7.4125 },
  "Times New Roman": { ...DIGITS(7.3281), "#": 7.3281, ",": 3.6641, ".": 3.6641, "/": 4.072, " ": 3.6641, T: 8.9526, h: 7.3281, "á": 6.5051, n: 7.3281, g: 7.3281, G: 10.5843, i: 4.072, "ê": 6.5051 },
  Cambria: { ...DIGITS(8.1196), "#": 9.0723, ",": 3.0045, ".": 3.0045, "/": 7.1816, " ": 3.2244, T: 8.6912, h: 8.0903, "á": 7.1523, n: 8.1782, g: 7.2402, G: 8.955, i: 4.0744, "ê": 7.1523 },
};
/** Font name, size (pt) and the canvas font that measures it. */
const FONTS = { Calibri: 11, Arial: 10, "Times New Roman": 11, Cambria: 11 } as const;
type Family = keyof typeof FONTS;

const familyOf = (font: string) => (Object.keys(ADVANCES) as Family[]).find((f) => font.includes(`"${f}"`))!;
const rawWidth = (family: Family, text: string) =>
  [...text].reduce((w, ch) => {
    const a = ADVANCES[family][ch];
    if (a === undefined) throw new Error(`no advance for ${ch}`);
    return w + a;
  }, 0);

/** Paints one cell (A1, default font of `family`) in a column `widthPx` wide. */
function paintCell(family: Family, text: string, widthPx: number, value: number | string = 1) {
  const sheet = { name: "S", layout: { defaultColWidthPx: widthPx }, cells: [{ row: 0, col: 0, value, text, style: 1 }], styles: [{}, { fontName: family, fontSize: FONTS[family] }] };
  const wb = fakeWorkbook([sheet]);
  const geo = SheetGeometry.fromLayout(wb.layout("S"));
  const tile = decodeTile(wb.tile("S", 0, 0, 10, 5));
  const { ctx, calls } = recordingContext();
  ctx.measureText = (t: string) => ({ width: rawWidth(familyOf(ctx.font as string), t) }) as TextMetrics;
  paintFrame(ctx, {
    geo,
    view: { width: 400, height: 100, scrollLeft: 0, scrollTop: 0 },
    dpr: 1,
    source: tileCellSource((r, c) => (r < 10 && c < 5 ? tile : undefined), 5),
    measure: new MeasureCache(ctx, 50_000, true),
    palette: LIGHT_PALETTE,
  });
  const runs = calls.filter((c): c is DrawCall => c.op === "fillText" && String(c.font).includes(`"${family}"`));
  return { geo, shown: runs.map((c) => String(c.args[0])).join(""), runs };
}

// Narrowest column (px) that shows the value in ONLYOFFICE.
const THRESHOLDS: Array<[Family, string, number]> = [
  ["Calibri", "1234567", 54],
  ["Calibri", "1.234.567,89", 80],
  ["Calibri", "21/01/2025", 73],
  ["Calibri", "Tháng Giêng 2025", 110],
  ["Arial", "1234567", 54],
  ["Arial", "21/01/2025", 69],
  ["Arial", "Tháng Giêng 2025", 111],
  ["Times New Roman", "1234567", 54],
  ["Times New Roman", "21/01/2025", 69],
  ["Times New Roman", "Tháng Giêng 2025", 114],
  ["Cambria", "1234567", 61],
  ["Cambria", "21/01/2025", 83],
  ["Cambria", "Tháng Giêng 2025", 117],
];

describe("cell fit like ONLYOFFICE (TASK-788)", () => {
  it("2 px padding each side plus the gridline: a W px cell holds W − 5 px of text", () => {
    expect(CELL_PAD).toBe(2);
    expect(innerWidth(64)).toBe(59);
    expect(innerWidth(64, 9)).toBe(50);
    expect(innerWidth(3)).toBe(0);
  });

  it("glyph advances snap to whole pixels; combining marks stay with their base", () => {
    const raw = (s: string) => rawWidth("Calibri", s);
    // Seven Calibri 11 digits: 52 px unrounded, 49 px as ONLYOFFICE lays them out.
    expect(raw("1234567")).toBeCloseTo(52, 0);
    expect(snappedWidth(raw, "1234567")).toBe(49);
    expect(clusters("Tháng")).toEqual(["T", "h", "á", "n", "g"]);
    // Every glyph of a run is drawn within half a pixel of its snapped position.
    const runs = snappedRuns(raw, "1234567");
    expect(runs.map(([t]) => t).join("")).toBe("1234567");
    let g = 0;
    for (const [t, dx] of runs) {
      for (let k = 0; k < t.length; k++, g++) expect(Math.abs(dx + raw(t.slice(0, k)) - 7 * g)).toBeLessThanOrEqual(0.5);
    }
    expect(runs.length).toBeLessThan(7);
  });

  it("places left, right and centred text on ONLYOFFICE's pixels", () => {
    expect(textLeft("left", 100, 199, 50)).toBe(102);
    expect(textLeft("left", 100, 199, 50, 9)).toBe(111);
    expect(textLeft("right", 100, 199, 50)).toBe(147);
    // Centred on the cell with its gridline, half up: (100 + 200 − 49) / 2 = 125.5 → 126.
    expect(textLeft("center", 100, 199, 49)).toBe(126);
    expect(textLeft("center", 100, 199, 50)).toBe(125);
  });

  it.each(THRESHOLDS)("%s %s shows at %i px and is ### one pixel narrower", (family, text, w) => {
    const fits = paintCell(family, text, w);
    expect(fits.shown).toBe(text);
    const narrow = paintCell(family, text, w - 1);
    expect(narrow.shown).toMatch(/^#+$/);
  });

  it("a number that just fits ends 2 px before the gridline, every glyph on the pixel grid", () => {
    const { geo, runs } = paintCell("Calibri", "1234567", 54);
    // Right-aligned: x0 + 54 − 1 (gridline) − 2 (padding) − 49 = x0 + 2.
    expect(Number(runs[0].args[1])).toBe(geo.headerW + 2);
    for (const r of runs) {
      const start = Number(r.args[1]) - geo.headerW - 2;
      const k = runs.slice(0, runs.indexOf(r)).reduce((n, p) => n + String(p.args[0]).length, 0);
      expect(start).toBe(7 * k);
    }
  });

  it("### fills the cell with as many # as ONLYOFFICE prints", () => {
    // Calibri `#` is 7.3 px → 7 on the pixel grid: 48 px of room hold 6.
    expect(paintCell("Calibri", "1234567", 53).shown).toBe("######");
    // Cambria `#` is 9.07 px → 9: 55 px hold 6.
    expect(paintCell("Cambria", "1234567", 60).shown).toBe("######");
  });
});
