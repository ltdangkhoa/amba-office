// Copy of the AMBA app spec `src/components/spreadsheet/canvas/paintFind.spec.ts` at commit 71782aa38, adapted to
// the package copies (`.js` imports; no formula view, tile client, charts or AMBA marks).
import { describe, expect, it } from "vitest";
import { decodeTile } from "./tileCodec.js";
import { recordingContext, fakeWorkbook, type FakeSheet } from "./canvasTestKit.testkit.js";
import { tileCellSource } from "./cellSource.js";
import { SheetGeometry } from "./geometry.js";
import { LIGHT_PALETTE } from "./paintCells.js";
import { paintFrame } from "./paintGrid.js";
import type { FindMarks } from "./paintMarks.js";
import { MeasureCache } from "./textLayout.js";

function frame(sheet: FakeSheet, find: FindMarks | null, view = { width: 640, height: 300, scrollLeft: 0, scrollTop: 0 }) {
  const wb = fakeWorkbook([sheet]);
  const geo = SheetGeometry.fromLayout(wb.layout(sheet.name));
  const tile = decodeTile(wb.tile(sheet.name, 0, 0, 2000, 20));
  const { ctx, calls } = recordingContext();
  paintFrame(ctx, { geo, view, dpr: 1, source: tileCellSource((r, c) => (r < 2000 && c < 20 ? tile : undefined), 20), measure: new MeasureCache(ctx), palette: LIGHT_PALETTE, find });
  const fills = (style: string) => calls.filter((c) => c.op === "fillRect" && c.fillStyle === style).map((c) => c.args);
  return { geo, calls, fills };
}

const sheet: FakeSheet = { name: "S", cells: [{ row: 0, col: 0, value: "x" }, { row: 2, col: 1, value: "x" }, { row: 1500, col: 0, value: "x" }] };
const matches = [{ row: 0, col: 0 }, { row: 2, col: 1 }, { row: 1500, col: 0 }];

describe("find highlights in the canvas grid (TASK-801)", () => {
  it("marks every visible match softly and the current one with a distinct stronger outline", () => {
    const { geo, fills } = frame(sheet, { matches, current: 1 });
    // A1: soft fill over the cell (64 × 20 px) and a 1 px outline.
    expect(fills(LIGHT_PALETTE.findFill)).toEqual([[geo.headerW, geo.headerH, 64, 20]]);
    expect(fills(LIGHT_PALETTE.findLine)).toHaveLength(4);
    // B3 is current: its own fill and a 2 px darker amber outline.
    const x = geo.headerW + 64;
    const y = geo.headerH + 40;
    expect(fills(LIGHT_PALETTE.findCurrentFill)).toEqual([[x, y, 64, 20]]);
    const line = fills(LIGHT_PALETTE.findCurrentLine);
    expect(line).toHaveLength(4);
    expect(line[0]).toEqual([x, y, 64, 2]);
    expect(LIGHT_PALETTE.findCurrentLine).not.toBe(LIGHT_PALETTE.findLine);
  });

  it("paints only the matches in view: row 1501 is off screen", () => {
    const { fills } = frame(sheet, { matches, current: -1 });
    expect(fills(LIGHT_PALETTE.findFill)).toHaveLength(2);
    expect(fills(LIGHT_PALETTE.findCurrentFill)).toHaveLength(0);
    // Scrolled down to it, only that one.
    const far = frame(sheet, { matches, current: 2 }, { width: 640, height: 300, scrollLeft: 0, scrollTop: 1500 * 20 - 40 });
    expect(far.fills(LIGHT_PALETTE.findFill)).toHaveLength(0);
    expect(far.fills(LIGHT_PALETTE.findCurrentFill)).toHaveLength(1);
  });

  it("marks in find yellow with an amber outline, the current match stronger (TASK-806)", () => {
    const rgba = (css: string) => {
      const m = /rgba\((\d+), (\d+), (\d+), ([\d.]+)\)/.exec(css);
      if (!m) throw new Error(css);
      return { r: +m[1], g: +m[2], b: +m[3], a: +m[4] };
    };
    // Composited on the white paper: yellow (red and green high, blue low), still light.
    const onWhite = (css: string) => {
      const c = rgba(css);
      return [c.r, c.g, c.b].map((v) => Math.round(v * c.a + 255 * (1 - c.a)));
    };
    const [r, g, b] = onWhite(LIGHT_PALETTE.findFill);
    expect(r).toBe(255);
    expect(g).toBeGreaterThan(230);
    expect(b).toBeLessThan(200);
    const [, cg, cb] = onWhite(LIGHT_PALETTE.findCurrentFill);
    expect(cg).toBeLessThan(g);
    expect(cb).toBeLessThan(b);
    // Translucent: painted over the cell text, which must stay readable.
    expect(rgba(LIGHT_PALETTE.findFill).a).toBeLessThan(0.5);
    expect(rgba(LIGHT_PALETTE.findCurrentFill).a).toBeLessThanOrEqual(0.6);
    expect(LIGHT_PALETTE.findCurrentLine).toBe("#D97706");
    expect(rgba(LIGHT_PALETTE.findLine)).toMatchObject({ r: 217, g: 119, b: 6 });
  });

  it("paints no highlight without a query", () => {
    const { calls } = frame(sheet, null);
    const styles = [LIGHT_PALETTE.findFill, LIGHT_PALETTE.findLine, LIGHT_PALETTE.findCurrentFill, LIGHT_PALETTE.findCurrentLine];
    expect(calls.some((c) => c.op === "fillRect" && styles.includes(String(c.fillStyle)))).toBe(false);
  });
});
