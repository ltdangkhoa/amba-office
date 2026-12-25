// The third kind of tile section 7: a formula cell that shows the value saved in the file, which
// may be out of date. The value stays, the amber triangle marks it, and a reader that does not know
// the kind (`tileCodecOld.testkit.ts`) shows the value without any mark.
import { describe, expect, it } from "vitest";
import { fakeWorkbook, recordingContext, texts, type DrawCall, type FakeSheet } from "./canvasTestKit.testkit.js";
import { tileCellSource } from "./cellSource.js";
import { SheetGeometry } from "./geometry.js";
import { LIGHT_PALETTE } from "./paintCells.js";
import { paintFrame } from "./paintGrid.js";
import { MeasureCache } from "./textLayout.js";
import { decodeTile, decodeTileSoA } from "./tileCodec.js";
import * as old from "./tileCodecOld.testkit.js";
import { encodeTile, type EncCell } from "./tileEncoder.testkit.js";

const AMBER = "#D97706";
const BLUE = "#6B8FD6";

/** A computed cell, a failed one, a plain formula, and in B2 one whose saved value may be out of date. */
const cells = (outdated: boolean): EncCell[] => [
  { row: 0, col: 0, value: 4, text: "4", formula: "2+2", amba: "" },
  { row: 0, col: 1, value: { error: "#AMBA?" }, formula: "FOO(1)", amba: "unsupported function FOO" },
  { row: 1, col: 0, value: 5, text: "5", formula: "A1+1" },
  { row: 1, col: 1, value: 1234.5, text: "1,234.50", formula: "FOO(A1)", outdated },
  { row: 2, col: 1, value: "north", formula: "FOO(A2)", outdated },
];

describe("a value that may be out of date in a tile", () => {
  const tile = (outdated: boolean, row0 = 0) =>
    new Uint8Array(encodeTile({ row0, col0: 0, rowCount: 4, colCount: 3, cells: cells(outdated).map((c) => ({ ...c, row: c.row + row0 })) }));

  it("is told from a computed and a failed one, and keeps the saved value", () => {
    const t = decodeTile(tile(true));
    expect(t.cells.map((c) => c.amba)).toEqual([{ note: null }, { note: "unsupported function FOO" }, undefined, { note: null, outdated: true }, { note: null, outdated: true }]);
    expect(t.cells[3]).toMatchObject({ text: "1,234.50", formula: "FOO(A1)", value: { kind: "number", value: 1234.5 } });
    expect(decodeTile(tile(false)).cells[3].amba).toBeUndefined();
  });

  it("marks a value that was computed from one, which an older reader takes for a computed one", () => {
    const bytes = new Uint8Array(encodeTile({ row0: 0, col0: 0, rowCount: 1, colCount: 1, cells: [{ row: 0, col: 0, value: 9, text: "9", formula: "B2+1", amba: "", outdated: true }] }));
    expect(decodeTile(bytes).cells[0].amba).toEqual({ note: null, outdated: true });
    expect(decodeTileSoA(bytes).cell(0).amba).toEqual({ note: null, outdated: true });
    expect(old.decodeTile(bytes).cells[0].amba).toEqual({ note: null });
  });

  it("reads the same in both decoders, in the last rows of a sheet too", () => {
    for (const row0 of [0, 1_048_572]) {
      const bytes = tile(true, row0);
      const a = decodeTile(bytes);
      const b = decodeTileSoA(bytes);
      expect(a.cells.filter((c) => c.amba?.outdated).map((c) => [c.row - row0, c.col])).toEqual([[1, 1], [2, 1]]);
      expect(a.cells.map((_, i) => b.cell(i))).toEqual(a.cells);
    }
  });

  it("an older reader shows the saved value like any other: no error, no mark, no other kind's note", () => {
    for (const row0 of [0, 1_048_572]) {
      const marked = tile(true, row0);
      const plain = tile(false, row0);
      expect(marked).not.toEqual(plain);
      expect(old.decodeTile(marked)).toEqual(old.decodeTile(plain));
      const [a, b] = [old.decodeTileSoA(marked), old.decodeTileSoA(plain)];
      const n = old.decodeTile(plain).cells.length;
      for (let i = 0; i < n; i++) expect(a.cell(i)).toEqual(b.cell(i));
      // The kinds it knows still reach it.
      expect(old.decodeTile(marked).cells.map((c) => c.amba)).toEqual([{ note: null }, { note: "unsupported function FOO" }, undefined, undefined, undefined]);
    }
  });
});

describe("the mark of a value that may be out of date", () => {
  function frame(sheet: FakeSheet, scroll = { left: 0, top: 0 }, computedMarks = true) {
    const wb = fakeWorkbook([sheet]);
    const geo = SheetGeometry.fromLayout(wb.layout(sheet.name));
    const tile = decodeTile(wb.tile(sheet.name, 0, 0, 20, 10));
    const { ctx, calls } = recordingContext();
    const view = { width: 640, height: 300, scrollLeft: scroll.left, scrollTop: scroll.top };
    paintFrame(ctx, { geo, view, dpr: 1, source: tileCellSource((r, c) => (r < 20 && c < 10 ? tile : undefined), 10), measure: new MeasureCache(ctx), palette: LIGHT_PALETTE, computedMarks });
    return { geo, view, calls };
  }
  const marks = (calls: DrawCall[], color: string) => calls.filter((c) => c.op === "fillRect" && c.fillStyle === color).map((c) => c.args);
  const triangle = (left: number, top: number) => [0, 1, 2, 3, 4].map((i) => [left + 1, top + 1 + i, 5 - i, 1]);
  const at = (f: ReturnType<typeof frame>, row: number, col: number) => {
    const [b] = f.geo.boxes({ firstRow: row, lastRow: row, firstCol: col, lastCol: col }, f.view);
    return triangle(b.left, b.top);
  };

  it("is the amber triangle, beside the other kinds; the text stays", () => {
    const f = frame({ name: "S", cells: cells(true) });
    expect(marks(f.calls, BLUE)).toEqual(at(f, 0, 0));
    expect(marks(f.calls, AMBER)).toEqual([...at(f, 0, 1), ...at(f, 1, 1), ...at(f, 2, 1)]);
    expect(texts(f.calls)).toEqual(texts(frame({ name: "S", cells: cells(false) }).calls));
    expect(texts(f.calls)).toContain("1,234.50");
  });

  it("alone, none, and switched off", () => {
    const one = (outdated: boolean): FakeSheet => ({ name: "S", cells: [{ row: 1, col: 1, value: 7, text: "7", formula: "FOO()", outdated }] });
    const f = frame(one(true));
    expect([marks(f.calls, BLUE), marks(f.calls, AMBER)]).toEqual([[], at(f, 1, 1)]);
    const none = frame(one(false)).calls;
    expect([...marks(none, BLUE), ...marks(none, AMBER)]).toEqual([]);
    expect(frame(one(true), undefined, false).calls).toEqual(none);
  });

  it("a merged area has it once, in its own corner", () => {
    const f = frame({
      name: "S",
      cells: [{ row: 1, col: 1, value: 7, text: "7", formula: "FOO()", outdated: true }],
      layout: { lastRow: 3, lastCol: 3, merges: [{ firstRow: 1, firstCol: 1, lastRow: 2, lastCol: 3 }] },
    });
    expect(marks(f.calls, AMBER)).toEqual(at(f, 1, 1));
  });

  it("a frozen cell keeps it in place while the rest scrolls", () => {
    const f = frame(
      {
        name: "S",
        cells: [
          { row: 0, col: 0, value: 1, text: "1", formula: "FOO()", outdated: true },
          { row: 6, col: 4, value: 2, text: "2", formula: "FOO()", outdated: true },
        ],
        layout: { lastRow: 19, lastCol: 9, frozen: { rows: 1, cols: 1, topLeft: null } },
      },
      { left: 64, top: 40 },
    );
    const rects = marks(f.calls, AMBER);
    expect(rects).toHaveLength(10);
    expect(rects).toEqual(expect.arrayContaining([...triangle(f.geo.headerW, f.geo.headerH), ...at(f, 6, 4)]));
  });
});
