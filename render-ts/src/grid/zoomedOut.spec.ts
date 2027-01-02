// What a sheet costs where a frame shows very much of it, or very little of something very large.
import { describe, expect, it } from "vitest";
import { fakeWorkbook, recordingContext, texts, type FakeSheet } from "./canvasTestKit.testkit.js";
import { tileCellSource } from "./cellSource.js";
import { SheetGeometry } from "./geometry.js";
import { LIGHT_PALETTE } from "./paintCells.js";
import { paintFrame } from "./paintGrid.js";
import { MeasureCache } from "./textLayout.js";
import { decodeTile } from "./tileCodec.js";

const text = (row: number, col: number, value: string) => ({ row, col, value });

function frame(sheet: FakeSheet, dpr: number, loaded = true, height = 300) {
  const wb = fakeWorkbook([sheet]);
  const geo = SheetGeometry.fromLayout(wb.layout(sheet.name), false);
  const tile = decodeTile(wb.tile(sheet.name, 0, 0, 50, 10));
  const { ctx, calls } = recordingContext();
  const measure = new MeasureCache(ctx);
  const source = tileCellSource((r, c) => (loaded && r < 50 && c < 10 ? tile : undefined), 10);
  const stats = paintFrame(ctx, { geo, view: { width: 640, height, scrollLeft: 0, scrollTop: 0 }, dpr, source, measure, palette: LIGHT_PALETTE });
  return { geo, calls, measure, stats };
}

describe("text too small to read", () => {
  const sheet: FakeSheet = { name: "S", cells: [text(0, 0, "abcd"), text(1, 1, "a text much longer than its cell is wide")] };
  it("is a line in its cell, and is not measured", () => {
    const tiny = frame(sheet, 0.2);
    expect([texts(tiny.calls), tiny.measure.misses, tiny.stats.texts]).toEqual([[], 0, 2]);
    const lines = tiny.calls.filter((c) => c.op === "fillRect" && c.fillStyle === "#00000080").map((c) => c.args as number[]);
    expect(lines).toHaveLength(2);
    const [short, long] = lines;
    expect(short[0]).toBeGreaterThan(0);
    expect(short[0] + short[2]).toBeLessThan(40);
    expect(long[0] + long[2]).toBeLessThanOrEqual(128);
    for (const [i, l] of lines.entries()) expect(l[1] >= 20 * i && l[1] + l[3] <= 20 * (i + 1)).toBe(true);
  });

  it("is text as soon as it can be read", () => {
    expect(texts(frame(sheet, 0.25).calls)).toContain("abcd");
  });
});

it("cells that are not loaded are one area", () => {
  const { calls, stats } = frame({ name: "S", cells: [] }, 1, false);
  const areas = calls.filter((c) => c.op === "fillRect" && c.fillStyle === LIGHT_PALETTE.placeholder);
  expect(areas.map((c) => c.args)).toEqual([[0, 0, 11 * 64, 16 * 20]]);
  expect(stats.placeholders).toBe(11 * 16);
});

describe("merges as high as the sheet", () => {
  const merges = Array.from({ length: 2_000 }, (_, i) => ({ firstRow: 1, lastRow: 1_048_570, firstCol: 2 * i, lastCol: 2 * i + 1 }));
  it("are found, and only their rows in view are read", () => {
    const geo = SheetGeometry.fromLayout(fakeWorkbook([{ name: "S", cells: [], layout: { merges } }]).layout("S"));
    expect(geo.mergeAt(900_000, 7)).toEqual(merges[3]);
    expect(geo.mergeAt(0, 7)).toBeNull();
    expect(geo.mergesIn(500, 510, 3, 4)).toEqual([merges[1], merges[2]]);
    let rows = 0;
    const source = { loaded: () => true, cellAt: () => null, forRow: () => void rows++ };
    const { ctx } = recordingContext();
    paintFrame(ctx, { geo, view: { width: 640, height: 300, scrollLeft: 0, scrollTop: 2_000 }, dpr: 1, source, measure: new MeasureCache(ctx), palette: LIGHT_PALETTE });
    expect(rows).toBeLessThan(200);
  });
});
