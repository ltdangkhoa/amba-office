// The grid's copy as HTML: shown text, formats, column widths and merges, read back by blockFromHtml.
import { describe, expect, it } from "vitest";
import type { CellRef } from "../grid/cellSource.js";
import { DEFAULT_STYLE } from "../grid/cellSource.js";
import { blockFromHtml } from "./clipboardParse.js";
import { COPY_ID, gridHtml } from "./gridClipboardHtml.js";

const cell = (text: string, style: Partial<CellRef["style"]> = {}, align: CellRef["cell"]["align"] = "left"): CellRef => ({
  cell: { row: 0, col: 0, flags: 0, style: 0, value: { kind: "text", value: text }, text, formula: null, color: null, align, fill: null, edit: null } as CellRef["cell"],
  style: { ...DEFAULT_STYLE, ...style },
});

describe("gridHtml", () => {
  it("carries the name of its copy", () => {
    const html = (copy?: string) => gridHtml({ copy, rows: [0], firstCol: 0, lastCol: 0, refs: [[null]], texts: [["x"]], merges: [], colPx: () => 64 });
    expect(COPY_ID.exec(html("a-1"))?.[1]).toBe("a-1");
    expect(COPY_ID.exec(html())).toBeNull();
  });

  it("writes column widths, formats, escaped text and line breaks", () => {
    const out = gridHtml({
      rows: [0, 1],
      firstCol: 0,
      lastCol: 1,
      refs: [[cell("Head", { bold: true, italic: true, fill: 0xffff00ff }), cell("1", {}, "right")], [cell("a & <b>"), null]],
      texts: [["Head", "1"], ["a & <b>", "x\ny"]],
      merges: [],
      colPx: (c) => (c === 0 ? 100.4 : 64),
    });
    expect(out).toBe(
      '<meta charset="utf-8"><table style="border-collapse:collapse"><colgroup><col style="width:100px"><col style="width:64px"></colgroup><tbody>' +
        '<tr><td style="font-weight:700;font-style:italic;background-color:#FFFF00">Head</td><td style="text-align:right">1</td></tr>' +
        "<tr><td>a &amp; &lt;b&gt;</td><td>x<br>y</td></tr></tbody></table>",
    );
  });

  it("writes one <col> for neighbours of one width, and none for very many widths", () => {
    const wide = (cols: number, colPx: (c: number) => number) =>
      gridHtml({ rows: [0], firstCol: 0, lastCol: cols - 1, refs: [[]], texts: [["x"]], merges: [], colPx });
    const tags = (html: string) => html.match(/<col [^>]*>/g) ?? [];
    expect(tags(wide(5, (c) => (c < 3 ? 64 : c === 3 ? 90 : 64)))).toEqual(['<col span="3" style="width:64px">', '<col style="width:90px">', '<col style="width:64px">']);
    expect(blockFromHtml(wide(5, (c) => (c < 3 ? 64 : 90)), "en")?.colWidths).toEqual([64, 64, 64, 90, 90]);
    expect(tags(wide(16384, () => 64))).toHaveLength(17);
    expect(tags(wide(1000, (c) => 20 + c))).toHaveLength(1000);
    const many = wide(16384, (c) => 20 + (c % 7));
    expect(many).not.toContain("<col");
    expect(many.match(/<td/g)).toHaveLength(16384);
  });

  it("clips merges to the range and counts only the copied rows in a rowspan", () => {
    const out = gridHtml({
      rows: [0, 2, 3],
      firstCol: 1,
      lastCol: 2,
      refs: [
        [cell("m"), cell("")],
        [cell(""), cell("")],
        [cell("z"), cell("w")],
      ],
      texts: [
        ["m", ""],
        ["", ""],
        ["z", "w"],
      ],
      // Rows 0–2, columns 0–2: clipped to columns 1–2; hidden row 1 is not counted.
      merges: [{ firstRow: 0, firstCol: 0, lastRow: 2, lastCol: 2 }],
      colPx: () => 64,
    });
    expect(out).toContain('<tr><td colspan="2" rowspan="2">m</td></tr><tr></tr><tr><td>z</td><td>w</td></tr>');
    const block = blockFromHtml(out, "en");
    expect(block?.merges).toEqual([{ firstRow: 0, firstCol: 0, lastRow: 1, lastCol: 1 }]);
    expect(block?.colWidths).toEqual([64, 64]);
  });
});
