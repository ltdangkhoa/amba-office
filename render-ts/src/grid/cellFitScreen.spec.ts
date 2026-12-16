// Copy of the AMBA app spec `src/components/spreadsheet/canvas/cellFitScreen.spec.ts` at commit 71782aa38, adapted to
// the package copies (`.js` imports; no formula view, tile client, charts or AMBA marks).
// TASK-789: on a Retina screen the grid fits text as ONLYOFFICE Desktop does there — glyph
// advances snapped to device pixels and the column's stored width at device precision — so a
// column ONLYOFFICE auto-fitted to its text keeps its gridline. At 1x the print rule of TASK-788
// (whole pixels, Excel's pixel width) still applies.
import { describe, expect, it } from "vitest";
import { decodeTile } from "./tileCodec.js";
import { fakeWorkbook, recordingContext } from "./canvasTestKit.testkit.js";
import { fitCellWidth, snappedWidth } from "./cellFit.js";
import { tileCellSource } from "./cellSource.js";
import { SheetGeometry } from "./geometry.js";
import { LIGHT_PALETTE } from "./paintCells.js";
import { paintFrame } from "./paintGrid.js";
import { MeasureCache } from "./textLayout.js";

/** Times New Roman 11 (Liberation Serif, same metrics) advances at 14.67 px, from canvas. */
const TNR: Record<string, number> = { Đ: 10.5843, i: 4.072, " ": 3.6641, Ổ: 10.5843, n: 7.3281, Á: 10.5843, p: 7.3281, x: 7.3281 };
const TEXT = "Đi Ổn Áp";
/** The width ONLYOFFICE Desktop stored when auto-fitting a column to TEXT (characters). */
const AUTO_FIT = 8.921875;

const raw = (t: string) => [...t].reduce((w, ch) => w + (TNR[ch] ?? 7), 0);

function paint(dpr: number) {
  const sheet = {
    name: "S",
    layout: { defaultColWidth: AUTO_FIT, defaultColWidthPx: 62 },
    cells: [
      { row: 0, col: 0, value: TEXT, text: TEXT, style: 1 },
      { row: 0, col: 2, value: "x", text: "x", style: 1 },
    ],
    styles: [{}, { fontName: "Times New Roman", fontSize: 11 }],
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
  // Overflowing text paints the gridline under it with the paper colour (a 1 px rect).
  const erased = calls.some((c) => c.op === "fillRect" && c.fillStyle === LIGHT_PALETTE.paper && c.args[2] === 1);
  const shown = calls.filter((c) => c.op === "fillText" && String(c.font).includes("Times New Roman")).map((c) => String(c.args[0])).join("");
  return { geo, erased, shown };
}

describe("cell fit on a Retina screen (TASK-789)", () => {
  it("the stored width counts at device precision; 1x keeps Excel's pixel width", () => {
    expect(fitCellWidth(62, AUTO_FIT, 1)).toBe(62);
    expect(fitCellWidth(62, AUTO_FIT, 2)).toBe(62.5);
    expect(fitCellWidth(274, 39.07421875, 2)).toBe(273.5);
    expect(fitCellWidth(62, undefined, 2)).toBe(62);
  });

  it("advances snap to half pixels at 2x", () => {
    const adv = (c: string) => TNR[c];
    expect(snappedWidth(adv, TEXT, 1)).toBe(59);
    expect(snappedWidth(adv, TEXT, 2)).toBe(57.5);
  });

  it("text in a column ONLYOFFICE auto-fitted to it keeps the gridline at 2x", () => {
    const at2 = paint(2);
    expect(at2.geo.colChars(0)).toBe(AUTO_FIT);
    expect(at2.shown).toBe(TEXT + "x");
    expect(at2.erased).toBe(false);
    // At 1x (x2t's print rule) the same text is 59 px in 57: it overflows into the empty B1.
    expect(paint(1).erased).toBe(true);
  });
});
