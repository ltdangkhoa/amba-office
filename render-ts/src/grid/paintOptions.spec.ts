// The optional parts of a frame: formula view, the computed-value mark and the selected
// drawing. Each is off unless the host sets it, and then the frame is what it was without it.
import { describe, expect, it } from "vitest";
import { decodeDisplayList } from "../ambd.js";
import { fakeWorkbook, recordingContext, texts, type DrawCall, type FakeSheet } from "./canvasTestKit.testkit.js";
import { tileCellSource } from "./cellSource.js";
import { SheetGeometry } from "./geometry.js";
import { DARK_HEADERS, LIGHT_PALETTE } from "./paintCells.js";
import { paintFrame, type FrameInput } from "./paintGrid.js";
import type { GridChart } from "./sheetDrawings.js";
import { MeasureCache } from "./textLayout.js";
import { decodeTile } from "./tileCodec.js";

const VIEW = { width: 640, height: 300, scrollLeft: 0, scrollTop: 0 };

function frame(sheet: FakeSheet, over: Partial<FrameInput> = {}) {
  const wb = fakeWorkbook([sheet]);
  const geo = SheetGeometry.fromLayout(wb.layout(sheet.name));
  const tile = decodeTile(wb.tile(sheet.name, 0, 0, 20, 10));
  const { ctx, calls } = recordingContext();
  paintFrame(ctx, { geo, view: VIEW, dpr: 1, source: tileCellSource((r, c) => (r < 20 && c < 10 ? tile : undefined), 10), measure: new MeasureCache(ctx), palette: LIGHT_PALETTE, ...over });
  return { geo, calls };
}

const textX = (calls: DrawCall[], s: string) => Number(calls.find((c) => c.op === "fillText" && c.args[0] === s)!.args[1]);

describe("formula view", () => {
  const sheet: FakeSheet = {
    name: "S",
    cells: [
      { row: 0, col: 0, value: 4, text: "4", formula: "2+2" },
      { row: 0, col: 1, value: 7, text: "7" },
      { row: 1, col: 0, value: 5, text: " 5 ", formula: "A1+1", fill: { at: 1, ch: "*" }, pads: [{ at: 0, ch: "(" }] },
      { row: 2, col: 0, value: 123456789, text: "123456789", formula: "SUM(A1:A2)*SUM(B1:B9)" },
    ],
  };

  it("shows formulas left-aligned in place of values; other cells keep their text", () => {
    const { calls, geo } = frame(sheet, { showFormulas: true });
    expect(texts(calls)).toEqual(expect.arrayContaining(["=2+2", "7", "=A1+1"]));
    expect(texts(calls).some((t) => /^ \*/.test(t))).toBe(false);
    expect(textX(calls, "=2+2")).toBe(geo.headerW + 2);
    expect(textX(calls, "7")).toBe(geo.headerW + 2 * 64 - 1 - 2 - 7);
  });

  it("a long formula is cut at its cell: neither #### nor overflow", () => {
    const { calls } = frame(sheet, { showFormulas: true });
    expect(texts(calls)).toContain("=SUM(A1:A2)*SUM(B1:B9)");
    expect(texts(calls).some((t) => /^#+$/.test(t))).toBe(false);
  });

  it("off or not set: values, as before", () => {
    const unset = frame(sheet).calls;
    expect(frame(sheet, { showFormulas: false }).calls).toEqual(unset);
    expect(texts(unset)).toContain("4");
    expect(texts(unset).some((t) => t.startsWith("="))).toBe(false);
  });
});

describe("the cell being typed in", () => {
  const long = "a text that is much longer than its cell";
  const sheet: FakeSheet = {
    name: "S",
    cells: [
      { row: 0, col: 0, value: long, text: long },
      { row: 1, col: 0, value: "below", text: "below" },
      { row: 3, col: 1, value: "merged", text: "merged" },
    ],
  };
  const merges = [{ firstRow: 3, lastRow: 4, firstCol: 1, lastCol: 2 }];

  it("does not paint its old text, which would show beside the editor", () => {
    expect(texts(frame(sheet).calls)).toEqual(expect.arrayContaining([long, "below", "merged"]));
    expect(texts(frame(sheet, { editing: { row: 0, col: 0 } }).calls)).not.toContain(long);
    expect(texts(frame(sheet, { editing: { row: 0, col: 0 } }).calls)).toContain("below");
    expect(texts(frame(sheet, { editing: { row: 3, col: 1 } }).calls)).not.toContain("merged");
  });

  it("nor that of a merged cell", () => {
    const geo = SheetGeometry.fromLayout({ ...fakeWorkbook([sheet]).layout("S"), merges });
    expect(texts(frame(sheet, { geo }).calls)).toContain("merged");
    expect(texts(frame(sheet, { geo, editing: { row: 3, col: 1 } }).calls)).not.toContain("merged");
  });

  it("none is typed in: as before", () => {
    expect(frame(sheet, { editing: null }).calls).toEqual(frame(sheet).calls);
  });
});

describe("computed-value mark", () => {
  const cells = (marked: boolean) => [
    { row: 0, col: 0, value: 4, text: "4", formula: "2+2", ...(marked ? { amba: "" } : {}) },
    { row: 1, col: 0, value: { error: "#N/A" }, formula: "X()", ...(marked ? { amba: "X is not supported" } : {}) },
  ];
  const marks = (calls: DrawCall[], color: string) => calls.filter((c) => c.op === "fillRect" && c.fillStyle === color).map((c) => c.args);

  it("on: a corner triangle, blue when computed, amber when not; it adds no text", () => {
    const { calls, geo } = frame({ name: "S", cells: cells(true) }, { computedMarks: true });
    const triangle = (y: number) => [0, 1, 2, 3, 4].map((i) => [geo.headerW + 1, y + 1 + i, 5 - i, 1]);
    expect(marks(calls, "#6B8FD6")).toEqual(triangle(geo.headerH));
    expect(marks(calls, "#D97706")).toEqual(triangle(geo.headerH + 20));
    expect(texts(calls)).toEqual(texts(frame({ name: "S", cells: cells(false) }).calls));
  });

  it("off or not set: the frame of a sheet with no computed value", () => {
    const plain = frame({ name: "S", cells: cells(false) }).calls;
    expect(frame({ name: "S", cells: cells(true) }).calls).toEqual(plain);
    expect(frame({ name: "S", cells: cells(true) }, { computedMarks: false }).calls).toEqual(plain);
  });
});

describe("selected drawing", () => {
  /** An empty display list of 30 × 15 pt. */
  function list() {
    const b = new Uint8Array(32);
    const v = new DataView(b.buffer);
    b.set([65, 77, 66, 68]);
    v.setUint16(4, 1, true);
    v.setFloat32(8, 30, true);
    v.setFloat32(12, 15, true);
    return decodeDisplayList(b);
  }
  const drawing: GridChart = { id: 1, name: "Shape", kind: "shape", from: { row: 1, col: 1, dx: 0, dy: 0 }, width: 100, height: 60, native: true, anchor: 0, list: list() };
  const sheet = (frozenRows = 0): FakeSheet => ({
    name: "S",
    cells: [{ row: 0, col: 0, value: "x" }],
    layout: { frozen: frozenRows ? { rows: frozenRows, cols: 0, topLeft: null } : null },
  });

  it("draws an outline and eight 6 px handles, under the headers", () => {
    const { calls, geo } = frame(sheet(), { drawing });
    const x = geo.headerW + 64;
    const y = geo.headerH + 20;
    const strokes = calls.filter((c) => c.op === "strokeRect");
    expect(strokes[0].args).toEqual([x + 0.5, y + 0.5, 99, 59]);
    expect(strokes).toHaveLength(9);
    const handles = calls.filter((c) => c.op === "fillRect" && c.fillStyle === "#fff").map((c) => c.args);
    expect(handles).toHaveLength(8);
    expect(handles[0]).toEqual([x - 3, y - 3, 6, 6]);
    expect(handles[7]).toEqual([x + 97, y + 57, 6, 6]);
    expect(calls.lastIndexOf(strokes[8])).toBeLessThan(calls.findIndex((c) => c.op === "fillText" && c.args[0] === "B"));
  });

  it("takes its colour from the palette and is clipped to every pane it crosses", () => {
    const wb = fakeWorkbook([sheet(2)]);
    const geo = SheetGeometry.fromLayout(wb.layout("S"));
    const { ctx, calls } = recordingContext();
    const colors: unknown[] = [];
    const stroke = (ctx as unknown as { strokeRect: (...a: number[]) => void }).strokeRect;
    Object.assign(ctx, {
      strokeRect: (...a: number[]) => {
        colors.push(ctx.strokeStyle);
        stroke(...a);
      },
    });
    paintFrame(ctx, { geo, view: VIEW, dpr: 1, source: tileCellSource(() => undefined, 10), measure: new MeasureCache(ctx), palette: { ...LIGHT_PALETTE, ...DARK_HEADERS }, drawing });
    expect(calls.filter((c) => c.op === "strokeRect")).toHaveLength(18);
    expect(new Set(colors)).toEqual(new Set([DARK_HEADERS.headerActiveText]));
  });

  it("null or not set: nothing is drawn for it", () => {
    const unset = frame(sheet()).calls;
    expect(frame(sheet(), { drawing: null }).calls).toEqual(unset);
    expect(unset.some((c) => c.op === "strokeRect")).toBe(false);
  });
});
