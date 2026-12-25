// A table row that goes on on the next page: the text of its first cell stands on both pages, and the cell beside
// it, which comes after all of that in the document, only on the first one. What is selected, copied and written
// goes by the order of the text, not by where the lines lie. The pages are those the layout writes for such a table.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import type { DocxFragmentInfo } from "./types";
import { pageBytes } from "../text/lines.testkit";
import type { DocCaret } from "./caretNav";
import { linedText } from "./linedText";
import { caretToOffset } from "./paraOffset";
import { decodeLinkedPage } from "./textLines";
import type { TypedPointer } from "./typedSpot";
import { useWordSelection } from "./useWordSelection";

const FOLDER = resolve(import.meta.dirname, "../../../tests/fixtures/text_links");
const pages = [0, 1].map((n) => decodeLinkedPage(new Uint8Array(readFileSync(`${FOLDER}/nested-table.${n}.bin`))).linked);
/** Each paragraph says its number: "12:12:1". */
const said = (paragraph: number, length: number) => `${paragraph}:`.repeat(20).slice(0, length);
const frags = pages.map((p) => p.pieces.map((q): DocxFragmentInfo => ({ page: p.page, paragraph: q.paragraph, start: q.lines[0].start, end: q.lines[0].end, rect: q.rect, text: said(q.paragraph, q.lines[0].end) }) as DocxFragmentInfo));
const texts = pages.map((p, n) => linedText(p, frags[n], false));

/** The caret in paragraph `p`, at `index`; `again`: in its row as it is drawn once more. */
function at(p: number, index: number, again = false): DocCaret {
  for (const [page, { pieces }] of pages.entries()) {
    const piece = pieces.findIndex((q) => q.paragraph === p && q.repeated === again);
    if (piece >= 0) return { page, line: texts[page].lined!.first[piece], index };
  }
  throw new Error(`no paragraph ${p}`);
}
function select(a: DocCaret, b: DocCaret, more: Partial<Parameters<typeof useWordSelection>[0]> = {}) {
  const s = useWordSelection({ textOf: (n) => texts[n], fragmentsOf: (n) => frags[n], pageCount: () => 2, sameStory: () => true, ...more });
  s.setFocus(a, false);
  s.setFocus(b, true);
  return s;
}
/** The paragraphs with something highlighted. */
const lit = (s: ReturnType<typeof select>) =>
  [0, 1].flatMap((n) => s.marksFor(n).flatMap(({ rect: r }) => pages[n].pieces.filter((q) => r.x >= q.rect.x - 1 && r.x + r.w <= q.rect.x + q.rect.w + 1 && r.y + r.h / 2 > q.lines[0].top && r.y + r.h / 2 < q.lines[0].bottom).map((q) => q.paragraph))).sort((a, b) => a - b);
/** What a format, a paste or a deletion takes as its two ends. */
const written = (s: ReturnType<typeof select>) => s.range.value!.map((c) => caretToOffset(texts[c.page], c, frags[c.page])!.paragraph);

describe("a selection over a row that goes on on the next page", () => {
  it("takes in, highlights and copies the lines that lie between its ends in the text", async () => {
    const s = select(at(12, 0), at(16, 4));
    expect(written(s)).toEqual([12, 16]);
    expect(s.text.value.split("\n")).toEqual([12, 13, 14, 15, 16].map((p) => said(p, p === 16 ? 4 : 6)));
    expect(lit(s)).toEqual([12, 13, 14, 15, 16]);
  });

  it.each([[14, 16], [16, 14]])("from paragraph %i to %i: the end that comes first in the text is the first one", (a, b) => {
    const s = select(at(a, a === 14 ? 0 : 2), at(b, b === 14 ? 0 : 2));
    expect(written(s)).toEqual([14, 16]);
    expect(lit(s)).toEqual([14, 15, 16]);
  });

  it("from a header row drawn again to a row of the first page: only what is between them", () => {
    const s = select(at(1, 0, true), at(7, 2));
    expect(written(s)).toEqual([1, 7]);
    expect(lit(s).filter((p) => p > 7)).toEqual([]);
  });

  it("from a header row to its copy on the next page: the row is one text, copied once", () => {
    const s = select(at(1, 2), at(2, 3, true));
    expect(written(s)).toEqual([1, 2]);
    expect(s.text.value).toBe(`${said(1, 3).slice(2)}\n${said(2, 3)}`);
    // Within one cell of it: the letters between the two places, on both copies.
    for (const [a, b] of [[3, 1], [1, 3]]) {
      const t = select(at(1, a), at(1, b, true));
      expect(t.text.value).toBe(said(1, 3).slice(1));
      expect(t.range.value!.map((c) => c.index)).toEqual([1, 3]);
      expect(lit(t)).toEqual([1, 1]);
    }
  });

  it("copies the same while the other page is not read", () => {
    const s = select(at(12, 0), at(16, 4), { textOf: (n) => (n ? null : texts[n]), fragmentsOf: (n) => frags[n].filter((_, i) => !pages[n].pieces[i].repeated) });
    expect(s.text.value).toBe(select(at(12, 0), at(16, 4)).text.value);
    expect(s.marksFor(0).length).toBeGreaterThan(0);
  });

  it("highlights the same on a page that is drawn with typed text", () => {
    const lines = texts.map((pt) => ({ pt: { lines: pt.lines }, frags: [], from: pt.lines.map((_, line) => ({ line, dy: 0 })), own: -1 }));
    const typed = () => ({ page: (n: number) => lines[n], on: (_: unknown, c: DocCaret) => c, caret: () => null }) as unknown as TypedPointer;
    for (const [a, b] of [[12, 16], [16, 14], [14, 16], [7, 9]]) expect(lit(select(at(a, 0), at(b, 2), { typed }))).toEqual(lit(select(at(a, 0), at(b, 2))));
  });

  it("without such a row nothing is other", () => {
    const s = select(at(7, 1), at(9, 2));
    expect(written(s)).toEqual([7, 9]);
    expect(lit(s)).toEqual([7, 8, 9]);
  });
});

describe("a header, which is drawn whole on each page", () => {
  const linked = [0, 1].map((page) => decodeLinkedPage(pageBytes({ page }, [0, 1].map((n) => ({ kind: 1, id: 0, paragraph: 100 + n, rect: { x: 72, y: 30 + 18 * n, w: 200, h: 18 }, lines: [{ text: "abcd" }] })))).linked);
  const own = linked.map((p) => p.pieces.map((q): DocxFragmentInfo => ({ page: p.page, paragraph: q.paragraph, start: 0, end: 4, rect: q.rect, text: "abcd" }) as DocxFragmentInfo));
  const read = linked.map((p, n) => linedText(p, own[n], true));

  it("is a text of its own on each page: a selection stays on the page it began on", () => {
    const s = useWordSelection({ textOf: (n) => read[n], fragmentsOf: (n) => own[n], pageCount: () => 2, sameStory: () => true });
    s.setFocus({ page: 0, line: 0, index: 1 }, false);
    s.setFocus({ page: 1, line: 1, index: 2 }, true);
    expect(s.sel.value!.focus).toMatchObject({ page: 0, line: 1, index: 4 });
    expect(s.text.value).toBe("bcd\nabcd");
    expect([s.marksFor(0).length, s.marksFor(1).length]).toEqual([2, 0]);
  });
});
