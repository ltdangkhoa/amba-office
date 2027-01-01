// The green corner of a number that is stored as text.
import { describe, expect, it } from "vitest";
import { fakeWorkbook, recordingContext, texts } from "./canvasTestKit.testkit.js";
import { tileCellSource } from "./cellSource.js";
import { SheetGeometry } from "./geometry.js";
import { LIGHT_PALETTE } from "./paintCells.js";
import { paintFrame } from "./paintGrid.js";
import { MeasureCache } from "./textLayout.js";
import { decodeTile, decodeTileSoA, isNumberText } from "./tileCodec.js";
import * as old from "./tileCodecOld.testkit.js";
import type { EncCell } from "./tileEncoder.testkit.js";

const GREEN = "#1E8E4E";
const cells = (numberText: boolean): EncCell[] => [
  { row: 0, col: 0, value: true },
  { row: 1, col: 1, value: "007", numberText },
  { row: 2, col: 1, value: "x" },
];

function frame(numberText: boolean, numberTextMarks = true) {
  const wb = fakeWorkbook([{ name: "S", cells: cells(numberText) }]);
  const geo = SheetGeometry.fromLayout(wb.layout("S"));
  const bytes = wb.tile("S", 0, 0, 20, 10);
  const tile = decodeTile(bytes);
  const { ctx, calls } = recordingContext();
  const view = { width: 640, height: 300, scrollLeft: 0, scrollTop: 0 };
  paintFrame(ctx, { geo, view, dpr: 1, source: tileCellSource((r, c) => (r < 20 && c < 10 ? tile : undefined), 10), measure: new MeasureCache(ctx), palette: LIGHT_PALETTE, numberTextMarks });
  const marks = calls.filter((c) => c.op === "fillRect" && c.fillStyle === GREEN).map((c) => c.args);
  const [box] = geo.boxes({ firstRow: 1, lastRow: 1, firstCol: 1, lastCol: 1 }, view);
  return { bytes, calls, marks, box };
}

describe("the mark of a number stored as text", () => {
  it("is a green corner in its cell alone; the text stays", () => {
    const f = frame(true);
    expect(f.marks).toEqual([0, 1, 2, 3, 4].map((i) => [f.box.left + 1, f.box.top + 1 + i, 5 - i, 1]));
    expect(texts(f.calls)).toEqual(texts(frame(false).calls));
    expect(frame(true, false).marks).toEqual([]);
  });

  it("is told by both decoders, and an older one reads the same text", () => {
    const { bytes } = frame(true);
    const all = decodeTile(bytes).cells;
    expect(all.map(isNumberText)).toEqual([false, true, false]);
    expect(all.map((_, i) => isNumberText(decodeTileSoA(bytes).cell(i)))).toEqual([false, true, false]);
    expect(old.decodeTile(bytes).cells[1]).toMatchObject({ value: { kind: "text", value: "007" }, text: "007" });
  });
});
