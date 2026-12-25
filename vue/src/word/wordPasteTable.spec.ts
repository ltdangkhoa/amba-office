// A spreadsheet range on the clipboard as a Word table: HTML from this package's grid, Excel and Sheets
// (text, formatting, merges, column widths) and TSV; plain text stays text.
import { describe, expect, it } from "vitest";
import { gridHtml } from "amba-office-render";
import { DEFAULT_TILE_STYLE as DEFAULT_STYLE, type CellRef } from "amba-office-render";
import { pastedTableOf } from "./wordPasteTable";

const html = (body: string) => `<meta charset="utf-8"><table>${body}</table>`;

describe("pastedTableOf", () => {
  it("reads the text, bold, colour, fill and alignment of an HTML table", () => {
    const r = pastedTableOf(
      html('<tr><td style="font-weight:700;color:#FF0000;background-color:#FFFF00;text-align:right">Total</td><td>1.234,5</td></tr><tr><td>a</td><td><i>b</i></td></tr>'),
      null,
    );
    expect(r).toMatchObject({ table: { rows: [[{ text: "Total", bold: true, color: "FF0000", fill: "FFFF00", align: "right" }, { text: "1.234,5" }], [{ text: "a" }, { text: "b", italic: true }]] } });
  });

  it("keeps the shown text, not what typing it into a cell would read", () => {
    const r = pastedTableOf(html("<tr><td>=SUM(A1)</td><td>0123</td></tr>"), null);
    expect(r).toMatchObject({ table: { rows: [[{ text: "=SUM(A1)" }, { text: "0123" }]] } });
  });

  it("turns colspan and rowspan into spans and leaves the covered cells out", () => {
    const r = pastedTableOf(html('<tr><td colspan="2">wide</td><td rowspan="2">tall</td></tr><tr><td>x</td><td>y</td></tr>'), null);
    expect(r).toMatchObject({ table: { rows: [[{ text: "wide", colSpan: 2 }, { text: "tall", rowSpan: 2 }], [{ text: "x" }, { text: "y" }]] } });
  });

  it("takes the column widths of <col> elements", () => {
    const r = pastedTableOf(html('<colgroup><col style="width:64px"><col style="width:192px"></colgroup><tr><td>a</td><td>b</td></tr>'), null);
    expect(r).toMatchObject({ table: { colWidths: [64, 192] } });
  });

  it("reads TSV of at least 2 x 2 as a plain table", () => {
    expect(pastedTableOf(null, "a\tb\nc\td")).toMatchObject({ table: { rows: [[{ text: "a" }, { text: "b" }], [{ text: "c" }, { text: "d" }]] } });
  });

  it("leaves single-line text, a lone row and prose to the text paste", () => {
    expect(pastedTableOf(null, "just a line")).toBeNull();
    expect(pastedTableOf(null, "a\tb")).toBeNull();
    expect(pastedTableOf(null, "one\ntwo")).toBeNull();
    expect(pastedTableOf("<p>hello</p>", "hello")).toBeNull();
    expect(pastedTableOf(html("<tr><td>only</td></tr>"), "only")).toBeNull();
  });

  it("refuses a range past the Word table limits", () => {
    const rows = Array.from({ length: 501 }, () => "a\tb").join("\n");
    expect(pastedTableOf(null, rows)).toEqual({ tooBig: true });
  });
});

describe("the grid's HTML copy read back as a Word table", () => {
  const cell = (text: string, style: Partial<CellRef["style"]> = {}): CellRef => ({
    cell: { row: 0, col: 0, flags: 0, style: 0, value: { kind: "text", value: text }, text, formula: null, color: null, align: "left", fill: null, edit: "" } as unknown as CellRef["cell"],
    style: { ...DEFAULT_STYLE, ...style },
  });

  it("keeps text, bold, fill, a merge and the column widths", () => {
    const out = gridHtml({
      rows: [0, 1],
      firstCol: 0,
      lastCol: 1,
      refs: [[cell("Head", { bold: true, fill: 0xffff00ff }), cell("")], [cell("a & b"), cell("c")]],
      texts: [["Head", ""], ["a & b", "c"]],
      merges: [{ firstRow: 0, firstCol: 0, lastRow: 0, lastCol: 1 }],
      colPx: (c) => (c === 0 ? 100 : 200),
    });
    const r = pastedTableOf(out, "Head\t\na & b\tc");
    expect(r).toMatchObject({
      table: {
        rows: [[{ text: "Head", bold: true, fill: "FFFF00", colSpan: 2 }], [{ text: "a & b" }, { text: "c" }]],
        colWidths: [100, 200],
      },
    });
  });
});
