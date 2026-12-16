// A cell's glyphs land where its width was measured: one face for measuring and drawing, and
// kerning inside a `fillText` taken into account (viewer 0.7c, "Total deb it").
import { describe, expect, it } from "vitest";
import { decodeTile } from "./tileCodec.js";
import { fakeWorkbook, recordingContext } from "./canvasTestKit.testkit.js";
import { clusters, snap } from "./cellFit.js";
import { tileCellSource } from "./cellSource.js";
import { SheetGeometry } from "./geometry.js";
import { LIGHT_PALETTE } from "./paintCells.js";
import { paintFrame } from "./paintGrid.js";
import { fontFor, MeasureCache } from "./textLayout.js";

/** Advances of a regular face at 14.67 px; a bold font string draws them 12% wider. */
const ADV: Record<string, number> = { T: 8.3, o: 7.6, t: 4.9, a: 7.1, l: 3.4, " ": 3.7, d: 7.6, e: 7.3, b: 7.6, i: 3.4, c: 6.3, r: 4.9 };
/** Pairs the face kerns when they sit in one `fillText`. */
const KERN: Record<string, number> = { To: -1.3, Ta: -0.9 };

/** Width of `text` in a CSS font, as a browser measures and draws one `fillText`. */
function drawn(font: string, text: string): number {
  const k = /\bbold\b/.test(font) ? 1.12 : 1;
  const size = /12px/.test(font) ? 12 / 14.67 : 1;
  const chars = [...text];
  let w = 0;
  chars.forEach((ch, i) => {
    w += (ADV[ch] ?? 7) * k * size;
    if (i > 0) w += (KERN[chars[i - 1] + ch] ?? 0) * size;
  });
  return w;
}

/** A recording context whose `measureText` uses its current font, as a canvas does. */
function fontContext() {
  const rec = recordingContext();
  rec.ctx.measureText = (t: string) => ({ width: drawn(rec.ctx.font, t) }) as TextMetrics;
  return rec;
}

/** Where each glyph of a line lands from `runs` drawn in `font`, against its snapped pen. */
function worstPenError(runs: Array<[string, number]>, font: string, line: string, dpr: number): number {
  const singles = clusters(line).map((c) => drawn(font, c));
  const want: number[] = [];
  singles.reduce((x, a) => (want.push(x), x + snap(a, dpr)), 0);
  const got: number[] = [];
  for (const [run, dx] of runs) clusters(run).forEach((_, i, cs) => got.push(dx + drawn(font, cs.slice(0, i + 1).join("")) - drawn(font, cs[i])));
  expect(got.length).toBe(want.length);
  return Math.max(...got.map((g, i) => Math.abs(g - want[i])));
}

const BOLD = fontFor({ fontName: "Calibri", fontSize: 11, bold: true, italic: false });

describe("grid text measured and drawn alike", () => {
  it("measures in the font asked for, whatever font the painter left on the context", () => {
    const { ctx } = fontContext();
    const m = new MeasureCache(ctx, 50_000, true);
    m.width(BOLD, "x");
    // The headers (or a `restore`) change the context's font after the cache last set it.
    ctx.font = `12px system-ui`;
    expect(m.width(BOLD, "Total debit")).toBeCloseTo([..."Total debit"].reduce((w, c) => w + Math.round(drawn(BOLD, c)), 0), 6);
    // Measuring leaves the painter's font in place.
    expect(ctx.font).toBe(`12px system-ui`);
  });

  it("places runs on the snapped pens with the browser's kerning inside a run", () => {
    for (const dpr of [1, 2]) {
      const { ctx } = fontContext();
      const m = new MeasureCache(ctx, 50_000, true);
      m.setDpr(dpr);
      for (const line of ["Total debit", "Total credit"]) {
        expect(worstPenError(m.runs(BOLD, line), BOLD, line, dpr)).toBeLessThanOrEqual(0.5 / dpr + 1e-9);
      }
    }
  });

  it("a bold cell painted over several frames keeps its glyphs on their pens", () => {
    const sheet = {
      name: "S",
      layout: { defaultColWidthPx: 120, defaultColWidth: 16.4 },
      cells: [
        { row: 0, col: 0, value: "Note", text: "Note", style: 0 },
        { row: 1, col: 0, value: "Total debit", text: "Total debit", style: 1 },
        { row: 2, col: 0, value: "Total credit", text: "Total credit", style: 1 },
      ],
      styles: [{ fontName: "Calibri", fontSize: 11 }, { fontName: "Calibri", fontSize: 11, bold: true }],
    };
    const wb = fakeWorkbook([sheet]);
    const geo = SheetGeometry.fromLayout(wb.layout("S"));
    const tile = decodeTile(wb.tile("S", 0, 0, 10, 5));
    const { ctx, calls } = fontContext();
    const measure = new MeasureCache(ctx, 50_000, true);
    measure.setDpr(2);
    const frame = (rows: number) =>
      paintFrame(ctx, {
        geo,
        view: { width: 400, height: 200, scrollLeft: 0, scrollTop: 0 },
        dpr: 2,
        source: tileCellSource((r, c) => (r < rows && c < 5 ? tile : undefined), 5),
        measure,
        palette: LIGHT_PALETTE,
      });
    // The first frame has only the first rows; the next, after the headers set their font, all.
    frame(1);
    calls.length = 0;
    frame(10);
    const rows = new Map<number, typeof calls>();
    for (const c of calls) if (c.op === "fillText" && c.font === BOLD) rows.set(Number(c.args[2]), [...(rows.get(Number(c.args[2])) ?? []), c]);
    const lines = [...rows.values()].map((parts) => {
      const x0 = Number(parts[0].args[1]);
      const runs = parts.map((c) => [String(c.args[0]), Number(c.args[1]) - x0] as [string, number]);
      const line = runs.map((r) => r[0]).join("");
      expect(worstPenError(runs, BOLD, line, 2)).toBeLessThanOrEqual(0.25 + 1e-9);
      return line;
    });
    expect(lines).toEqual(["Total debit", "Total credit"]);
  });
});
