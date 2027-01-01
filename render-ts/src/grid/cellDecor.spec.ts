// Specs run against the package's own modules (`.js` imports; no formula view, tile client, charts or host-computed marks).
import { describe, expect, it } from "vitest";
import { decodeTile, decodeTileSoA } from "./tileCodec.js";
import { fillCell, paintGraphic, patternBit } from "./cellDecor.js";
import { encodeTile } from "./tileEncoder.testkit.js";
import type { Ctx2D } from "./paintCells.js";

function recorder() {
  const rects: Array<{ style: unknown; x: number; y: number; w: number; h: number }> = [];
  const ctx = {
    fillStyle: "" as unknown,
    fillRect(x: number, y: number, w: number, h: number) {
      rects.push({ style: this.fillStyle, x, y, w, h });
    },
  };
  return { ctx: ctx as unknown as Ctx2D, rects };
}

const share = (name: Parameters<typeof patternBit>[0]) => {
  let n = 0;
  for (let y = 0; y < 8; y++) for (let x = 0; x < 8; x++) if (patternBit(name, x, y)) n++;
  return n / 64;
};

describe("cell decorations", () => {
  it("pattern bitmaps cover what Excel's names say", () => {
    expect(share("gray0625")).toBe(0.0625);
    expect(share("gray125")).toBe(0.125);
    expect(share("lightGray")).toBe(0.25);
    expect(share("mediumGray")).toBe(0.5);
    expect(share("darkGray")).toBe(0.75);
    expect(share("lightHorizontal")).toBe(0.25);
    expect(share("darkHorizontal")).toBe(0.5);
    expect(patternBit("lightVertical", 0, 3)).toBe(true);
    expect(patternBit("lightVertical", 1, 3)).toBe(false);
  });

  it("falls back to the blended colour when the context cannot draw patterns", () => {
    const { ctx, rects } = recorder();
    fillCell(ctx, 0xc0c0c0ff, { name: "lightTrellis", fg: 0xff0000ff, bg: 0xffff00ff }, 1, 2, 30, 10);
    expect(rects).toEqual([{ style: "#C0C0C0", x: 1, y: 2, w: 30, h: 10 }]);
  });

  it("draws a data bar inside the cell and an icon at its left", () => {
    const { ctx, rects } = recorder();
    paintGraphic(ctx, { kind: "dataBar", start: 0, end: 0.5, color: 0x638ec6ff }, 10, 20, 104, 20);
    expect(rects[0]).toMatchObject({ style: "#638EC6", x: 12, y: 22, w: 50 });
    const icon = recorder();
    paintGraphic(icon.ctx, { kind: "icon", set: 0, index: 2 }, 0, 0, 64, 20);
    expect(icon.rects.length).toBeGreaterThan(0);
    expect(icon.rects.every((r) => r.style === "#63BE7B" && r.x < 16)).toBe(true);
  });

  it("tile sections 8 and 9 round-trip", () => {
    const bytes = encodeTile({
      row0: 0,
      col0: 0,
      rowCount: 2,
      colCount: 2,
      styles: [{}, { fill: 0xbfbfbfff, pattern: { name: "gray125", fg: 0x000000ff, bg: 0xffffffff } }],
      cells: [
        { row: 0, col: 0, value: "p", style: 1 },
        { row: 1, col: 1, value: 5, graphic: { kind: "dataBar", start: 0, end: 0.25, color: 0x638ec6ff } },
      ],
    });
    const t = decodeTile(bytes);
    expect(t.styles[1].pattern).toEqual({ name: "gray125", fg: 0x000000ff, bg: 0xffffffff });
    expect(t.styles[0].pattern).toBeUndefined();
    expect(t.cells[1].graphic).toEqual({ kind: "dataBar", start: 0, end: 0.25, color: 0x638ec6ff });
  });

  it("gives a cell with both its icon and the bar under it", () => {
    const bar = { kind: "dataBar", start: 0, end: 0.25, color: 0x638ec6ff } as const;
    const graphic = { kind: "icon", set: 3, index: 2 } as const;
    const bytes = encodeTile({ row0: 0, col0: 0, rowCount: 1, colCount: 1, styles: [{}], cells: [{ row: 0, col: 0, value: 5, bar, graphic }] });
    for (const cell of [decodeTile(bytes).cells[0], decodeTileSoA(bytes).cell(0)]) expect({ bar: cell.bar, graphic: cell.graphic }).toEqual({ bar, graphic });
  });
});
