// Copy of the AMBA app spec `src/components/spreadsheet/canvas/paint.spec.ts` at commit 71782aa38, adapted to
// the package copies (`.js` imports; no formula view, tile client, charts or AMBA marks).
import { describe, expect, it } from "vitest";
import { decodeTile } from "./tileCodec.js";
import { Axis } from "./axis.js";
import { tileCellSource, type CellSource } from "./cellSource.js";
import { recordingContext, texts, fakeWorkbook, type FakeSheet } from "./canvasTestKit.testkit.js";
import { SheetGeometry } from "./geometry.js";
import { LIGHT_PALETTE, type PaintStats } from "./paintCells.js";
import { paintFrame } from "./paintGrid.js";
import { expandFill, fontFor, hashes, MeasureCache, overflowSpan, wrapLines, type Measurer } from "./textLayout.js";

const m7: Measurer = { width: (_f, t) => [...t].length * 7 };

describe("text layout (TASK-753)", () => {
  it("wraps on spaces, keeps newlines and breaks words longer than a line", () => {
    expect(wrapLines(m7, "f", "Doanh thu thuần năm nay", 70)).toEqual(["Doanh thu", "thuần năm", "nay"]);
    expect(wrapLines(m7, "f", "a\n\nb", 70)).toEqual(["a", "", "b"]);
    expect(wrapLines(m7, "f", "ABCDEFGHIJKLMN", 35)).toEqual(["ABCDE", "FGHIJ", "KLMN"]);
  });

  it("#### fills the width; a *x fill repeats its character", () => {
    expect(hashes(m7, "f", 30)).toBe("####");
    expect(hashes(m7, "f", 3)).toBe("#");
    expect(expandFill(m7, "f", "₫1,234", { at: 1, ch: " " }, 70)).toBe("₫    1,234");
  });

  it("caches measurements per font and text", () => {
    const { ctx } = recordingContext();
    const m = new MeasureCache(ctx);
    expect(m.width("a", "xyz")).toBe(21);
    m.width("a", "xyz");
    m.width("b", "xyz");
    expect([m.hits, m.misses, m.size]).toEqual([1, 2, 2]);
  });

  it("fonts carry a Vietnamese-capable fallback chain and Carlito for Calibri", () => {
    const f = fontFor({ fontName: "Calibri", fontSize: 11, bold: true, italic: false });
    // Full size: the bundled Carlito has Calibri's widths (no 10% shrink any more).
    expect(f).toMatch(/^bold 14\.67px "Calibri", "Carlito", "Noto Sans"/);
    expect(fontFor({ fontName: "Cambria", fontSize: 12, bold: false, italic: false })).toMatch(/^16px "Cambria", "Caladea", "Noto Sans"/);
    expect(fontFor({ fontName: "Times New Roman", fontSize: 12, bold: false, italic: true })).toMatch(
      /^italic 16px "Times New Roman", "Liberation Serif", "Noto Sans"/,
    );
    expect(fontFor({ fontName: "Arial", fontSize: 10, bold: false, italic: false })).toMatch(/^13\.33px "Arial", "Liberation Sans", "Noto Sans"/);
    expect(fontFor({ fontName: "Verdana", fontSize: 10, bold: false, italic: false })).toMatch(/^13\.33px "Verdana", "Noto Sans"/);
  });

  it("overflow: into empty right neighbours for left text, left for right text, both ways centred", () => {
    const cols = new Axis(20, 50);
    const filled = new Set(["0:5", "0:0"]);
    const src: CellSource = {
      loaded: () => true,
      cellAt: (r, c) => (filled.has(`${r}:${c}`) ? ({ cell: { value: { kind: "text", value: "x" } } } as never) : null),
      forRow: () => {},
    };
    const none = () => false;
    expect(overflowSpan({ row: 0, col: 2, need: 120, align: "left", cols, source: src, isMerged: none })).toMatchObject({ c0: 2, c1: 4 });
    // Stops at a non-empty cell (col 5) even when the text needs more.
    expect(overflowSpan({ row: 0, col: 2, need: 400, align: "left", cols, source: src, isMerged: none })).toMatchObject({ c0: 2, c1: 4 });
    expect(overflowSpan({ row: 0, col: 3, need: 120, align: "right", cols, source: src, isMerged: none })).toMatchObject({ c0: 1, c1: 3 });
    expect(overflowSpan({ row: 0, col: 2, need: 140, align: "center", cols, source: src, isMerged: none })).toMatchObject({ c0: 1, c1: 3 });
    // A merged or not yet loaded neighbour blocks it; text that fits stays home.
    expect(overflowSpan({ row: 0, col: 2, need: 120, align: "left", cols, source: src, isMerged: (_r, c) => c === 3 })).toMatchObject({ c0: 2, c1: 2 });
    expect(overflowSpan({ row: 0, col: 2, need: 120, align: "left", cols, source: { ...src, loaded: (_r, c) => c < 3 }, isMerged: none })).toMatchObject({ c0: 2, c1: 2 });
    expect(overflowSpan({ row: 0, col: 2, need: 40, align: "left", cols, source: src, isMerged: none })).toMatchObject({ c0: 2, c1: 2 });
  });
});

function sourceFor(sheet: FakeSheet, rows = 50, cols = 20): CellSource {
  const wb = fakeWorkbook([sheet]);
  const tile = decodeTile(wb.tile(sheet.name, 0, 0, rows, cols));
  return tileCellSource((r, c) => (r < rows && c < cols ? tile : undefined), cols);
}

function frame(sheet: FakeSheet, opts: { width?: number; height?: number; scrollTop?: number } = {}) {
  const wb = fakeWorkbook([sheet]);
  const geo = SheetGeometry.fromLayout(wb.layout(sheet.name));
  const { ctx, calls } = recordingContext();
  const stats: PaintStats = paintFrame(ctx, {
    geo,
    view: { width: opts.width ?? 640, height: opts.height ?? 300, scrollLeft: 0, scrollTop: opts.scrollTop ?? 0 },
    dpr: 2,
    source: sourceFor(sheet),
    measure: new MeasureCache(ctx),
    palette: LIGHT_PALETTE,
  });
  return { calls, stats, geo };
}

describe("hidden columns and rows in the headers (TASK-800)", () => {
  it("paint Excel's double divider where they start, also for hidden column A and row 1", () => {
    const hidden = { name: "S", cells: [], layout: { cols: [{ first: 2, last: 3, size: 0, hidden: true }], rows: [{ first: 1, last: 1, size: 0, hidden: true }] } };
    const { calls, geo } = frame(hidden);
    const marks = calls.filter((c) => c.op === "fillRect" && c.fillStyle === LIGHT_PALETTE.headerText);
    const at = (x: number, y: number, w: number, h: number) => marks.some((c) => c.args[0] === x && c.args[1] === y && c.args[2] === w && c.args[3] === h);
    // C–D hidden: one double line at B's right edge (x = headerW + 128), not one per hidden column.
    const edge = geo.headerW + 128;
    expect(at(edge - 1, 0, 1, geo.headerH) && at(edge - 3, 0, 1, geo.headerH)).toBe(true);
    // Row 2 hidden: the same across the row header at row 1's bottom.
    const bottom = geo.headerH + 20;
    expect(at(0, bottom - 1, geo.headerW, 1) && at(0, bottom - 3, geo.headerW, 1)).toBe(true);
    expect(marks).toHaveLength(4);
    expect(texts(calls)).not.toContain("C");
    expect(texts(calls)).toContain("E");

    const first = frame({ name: "S", cells: [], layout: { cols: [{ first: 0, last: 0, size: 0, hidden: true }], rows: [{ first: 0, last: 0, size: 0, hidden: true }] } });
    const m2 = first.calls.filter((c) => c.op === "fillRect" && c.fillStyle === LIGHT_PALETTE.headerText);
    expect(m2.map((c) => c.args.slice(0, 2))).toEqual(expect.arrayContaining([[first.geo.headerW, 0], [first.geo.headerW + 2, 0], [0, first.geo.headerH], [0, first.geo.headerH + 2]]));
  });

  it("no marker without hidden columns or rows", () => {
    const { calls } = frame({ name: "S", cells: [] });
    expect(calls.some((c) => c.op === "fillRect" && c.fillStyle === LIGHT_PALETTE.headerText)).toBe(false);
  });
});

describe("painting from tiles (TASK-753)", () => {
  it("scales to devicePixelRatio, paints headers, fills, text and gridlines", () => {
    const { calls, stats } = frame({
      name: "S",
      cells: [
        { row: 0, col: 0, value: "Tên", style: 1 },
        { row: 1, col: 1, value: 1234.5, text: "1.234,50" },
      ],
      styles: [{}, { bold: true, fill: 0xffff00ff }],
    });
    expect(calls[0]).toEqual({ op: "setTransform", args: [2, 0, 0, 2, 0, 0], fillStyle: "#000" });
    const t = texts(calls);
    expect(t).toEqual(expect.arrayContaining(["Tên", "1.234,50", "A", "B", "1", "2"]));
    expect(calls.some((c) => c.op === "fillRect" && c.fillStyle === "#FFFF00")).toBe(true);
    expect(calls.find((c) => c.op === "fillText" && c.args[0] === "Tên")?.font).toMatch(/^bold /);
    expect(stats.placeholders).toBe(0);
    expect(stats.texts).toBe(2);
  });

  it("General aligns numbers right and text left", () => {
    const { calls, geo } = frame({ name: "S", cells: [{ row: 0, col: 0, value: "ab" }, { row: 0, col: 1, value: 12, text: "12" }] });
    const x = (s: string) => Number(calls.find((c) => c.op === "fillText" && c.args[0] === s)!.args[1]);
    // TASK-788: 2 px padding (Excel's and ONLYOFFICE's), before the gridline on the right.
    expect(x("ab")).toBe(geo.headerW + 2);
    expect(x("12")).toBe(geo.headerW + 64 + 64 - 1 - 2 - 14);
  });

  it("long text overflows into empty neighbours and erases their gridlines; numbers that do not fit show ####", () => {
    const long = "Chênh lệch tỷ giá cuối kỳ"; // 25 chars × 7 px = 175 px
    const { calls, geo } = frame({
      name: "S",
      cells: [
        { row: 0, col: 0, value: long },
        { row: 1, col: 0, value: 123456789012, text: "123456789012" },
        { row: 2, col: 0, value: long },
        { row: 2, col: 1, value: "x" },
        { row: 3, col: 0, value: 123456789, text: "123456789" },
      ],
    });
    // Row 1: the text spans A–C, so it needs no clip of its own.
    const first = calls.findIndex((c) => c.op === "fillText" && c.args[0] === long);
    expect(calls[first - 1].op).not.toBe("clip");
    // The gridlines between A|B and B|C under it are painted over with paper.
    const erased = calls.filter((c) => c.op === "fillRect" && c.fillStyle === "#FFFFFF" && c.args[2] === 1 && c.args[1] === geo.headerH);
    expect(erased.map((c) => c.args[0])).toEqual([geo.headerW + 63, geo.headerW + 127]);
    expect(texts(calls)).toContain("########");
    // Fonts have Excel's widths now: a number just too wide is not squeezed into the cell.
    expect(texts(calls)).not.toContain("123456789");
    expect(calls.some((c) => c.op === "fillText" && c.args.length > 3)).toBe(false);
    // Row 3: B is not empty, so the text is clipped to A.
    const third = calls.filter((c) => c.op === "fillText" && c.args[0] === long)[1];
    const r3 = calls.slice(0, calls.indexOf(third)).reverse().find((c) => c.op === "rect")!;
    expect(r3.args[2]).toBe(63);
  });

  it("shortens General numbers to the column like Excel and shows more digits in a wider column (X2P-F12)", () => {
    const cells = [
      { row: 0, col: 0, value: 28.2119213, text: "28.2119213", style: 1 },
      { row: 1, col: 0, value: 123456789012, text: "1.23457E+11", style: 1 },
      { row: 2, col: 0, value: 28.2119213, text: "28.2119213" },
    ];
    const styles = [{}, { general: true }];
    // 7 px per glyph: a 64 px column holds 8 characters.
    const narrow = texts(frame({ name: "S", cells, styles }).calls);
    expect(narrow).toEqual(expect.arrayContaining(["28.21192", "1.23E+11", "########"]));
    const wide = texts(frame({ name: "S", cells, styles, layout: { cols: [{ first: 0, last: 0, size: 20, hidden: false }] } }).calls);
    expect(wide).toEqual(expect.arrayContaining(["28.2119213", "1.23457E+11"]));
  });

  it("shrink to fit draws a smaller font in the cell instead of overflow or #### (X2P-F5)", () => {
    const long = "Chênh lệch tỷ giá cuối kỳ"; // 175 px at 7 px per glyph
    const { calls } = frame({
      name: "S",
      cells: [
        { row: 0, col: 0, value: long, style: 1 },
        { row: 1, col: 0, value: 123456789012, text: "123456789012", style: 1 },
      ],
      styles: [{}, { shrink: true }],
    });
    const text = calls.find((c) => c.op === "fillText" && c.args[0] === long)!;
    expect(Number(/(\d+(\.\d+)?)px/.exec(String(text.font))![1])).toBeLessThan(14.67);
    expect(texts(calls)).toContain("123456789012");
    expect(texts(calls)).not.toContain("########");
    // No overflow: the text is clipped to column A.
    const clip = calls.slice(0, calls.indexOf(text)).reverse().find((c) => c.op === "rect")!;
    expect(clip.args[2]).toBe(63);
  });

  it("wraps within the cell, paints a merge once over its whole area and skips its inner borders", () => {
    const thin = { style: "thin" as const, color: null };
    const { calls, geo } = frame({
      name: "S",
      layout: { merges: [{ firstRow: 0, firstCol: 0, lastRow: 1, lastCol: 2 }], rows: [{ first: 3, last: 3, size: 45, hidden: false }] },
      cells: [
        { row: 0, col: 0, value: "Tiêu đề", style: 1 },
        { row: 0, col: 1, value: null, style: 1 },
        { row: 1, col: 2, value: null, style: 1 },
        { row: 3, col: 0, value: "một hai ba bốn năm sáu", style: 2 },
      ],
      styles: [{}, { hAlign: "center", fill: 0xddebf7ff, borders: [thin, thin, thin, thin] }, { wrap: true }],
    });
    expect(texts(calls).filter((t) => t === "Tiêu đề")).toHaveLength(1);
    const title = calls.find((c) => c.op === "fillText" && c.args[0] === "Tiêu đề")!;
    // Centred over three columns, on a whole pixel (half up), as ONLYOFFICE places it.
    expect(Number(title.args[1])).toBe(geo.headerW + Math.round((3 * 64 - 49) / 2));
    const mergeFill = calls.find((c) => c.op === "fillRect" && c.fillStyle === "#DDEBF7" && c.args[2] === 3 * 64)!;
    expect(mergeFill.args[3]).toBe(40);
    // Borders (black thin fills): outer edges only, so no vertical line at the inner column boundaries.
    const vertical = calls.filter((c) => c.op === "fillRect" && c.fillStyle === "#000000" && c.args[2] === 1 && Number(c.args[3]) > 1);
    expect(vertical.map((c) => c.args[0])).toEqual([geo.headerW - 1, geo.headerW + 191]);
    expect(texts(calls)).toEqual(expect.arrayContaining(["một hai", "ba bốn", "năm sáu"]));
  });

  it("shows placeholders where tiles are missing and the display text of a formula cell", () => {
    const wb = fakeWorkbook([{ name: "S", cells: [{ row: 0, col: 0, value: 4, formula: "2+2" }] }]);
    const geo = SheetGeometry.fromLayout(wb.layout("S"));
    const tile = decodeTile(wb.tile("S", 0, 0, 5, 5));
    const { ctx, calls } = recordingContext();
    const stats = paintFrame(ctx, {
      geo,
      view: { width: 640, height: 300, scrollLeft: 0, scrollTop: 0 },
      dpr: 1,
      source: tileCellSource((r, c) => (r < 5 && c < 5 ? tile : undefined), 5),
      measure: new MeasureCache(ctx),
      palette: LIGHT_PALETTE,
    });
    expect(stats.placeholders).toBeGreaterThan(0);
    expect(texts(calls)).toContain("4");
  });

  it("frozen panes paint as their own regions with an edge line", () => {
    const { calls, geo } = frame({ name: "S", layout: { frozen: { rows: 1, cols: 1, topLeft: [1, 1] } }, cells: [{ row: 0, col: 0, value: "góc" }, { row: 40, col: 5, value: "xa" }] }, { scrollTop: 600 });
    expect(texts(calls)).toContain("góc");
    expect(calls.some((c) => c.op === "fillRect" && c.fillStyle === LIGHT_PALETTE.frozenLine && c.args[1] === geo.headerH + 19)).toBe(true);
    // Four clipped regions plus the header panes.
    expect(calls.filter((c) => c.op === "clip").length).toBeGreaterThanOrEqual(4);
  });
});
