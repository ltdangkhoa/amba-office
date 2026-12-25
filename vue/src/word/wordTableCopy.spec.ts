import { describe, expect, it } from "vitest";
import type { DocxTableMap, DocxFragmentInfo, DocxPageLayout } from "./types";
import type { PageText } from "./pageText";
import { tableClip } from "./wordTableCopy";

const texts = ["Mục", "Mô tả", "SL", "A1", "Bút bi", "10", "Tom & <Jerry>", "x"];
// Two rows of four cells, paragraph n in cell n; "Mục" is bold, "Mô tả" italic.
const tables: DocxTableMap[] = [{ cells: texts.map((_, n) => ({ row: n >> 2, col: n & 3, colSpan: 1, vMerge: 0 as const, first: n, last: n })) }];
// Each fragment sits on its own x, so a painted line finds its paragraph by its box.
const fragments: DocxFragmentInfo[] = texts.map((text, n) => ({ paragraph: n, page: 0, rect: { x: n * 10, y: 0, w: 10, h: 10 }, start: 0, end: text.length, text }));
const layout = { fileVersion: "v", pageCount: 1, pages: [], headings: [], fragments, paragraphCount: 8, tables } as unknown as DocxPageLayout;
const page: PageText = {
  lines: texts.map((text, n) => ({ baseline: 5, top: 0, bottom: 10, chars: [], laid: { frag: fragments[n], piece: n, line: 0, offsets: [0], xs: [n * 10] }, text, font: n === 0 ? "bold 12px Arial" : n === 1 ? "italic 12px Arial" : "12px Arial", box: { x0: n * 10, x1: n * 10 + 10 } })),
};
const input = (a: number, b: number) => ({ tables, layout, ends: [a, b] as [number, number], textOf: () => page, fragmentsOf: () => fragments });

describe("tableClip", () => {
  it("puts one row per line and a tab between cells", () => {
    expect(tableClip(input(0, 7))!.text).toBe("Mục\tMô tả\tSL\tA1\nBút bi\t10\tTom & <Jerry>\tx");
  });

  it("keeps bold and italic in the HTML table and escapes the text", () => {
    const c = tableClip(input(0, 7))!;
    expect(c.html.startsWith("<table><tr><td><b>Mục</b></td><td><i>Mô tả</i></td><td>SL</td>")).toBe(true);
    expect(c.html).toContain("<td>Tom &amp; &lt;Jerry&gt;</td>");
  });

  it("copies the rectangle of a partial selection", () => {
    expect(tableClip(input(1, 6))!.text).toBe("Mô tả\tSL\n10\tTom & <Jerry>");
  });

  it("leaves a selection inside one cell, or leaving the table, as plain text", () => {
    expect(tableClip(input(2, 2))).toBeNull();
    expect(tableClip(input(2, 99))).toBeNull();
    expect(tableClip({ ...input(0, 7), tables: undefined })).toBeNull();
  });
});
