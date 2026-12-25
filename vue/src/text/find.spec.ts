// Text found and copied on pages written by hand.
import { describe, expect, it } from "vitest";
import { findOnPage, textBetween } from "./find";
import { hit, type TextPlace } from "./lines";
import { CHAR, document, LEFT, LINE, rect, TOP, type PieceSpec } from "./lines.testkit";

const PIECES: PieceSpec[] = [
  { paragraph: 0, lines: [{ text: "Doanh thu " }, { text: "bán\uFFFC hàng", next: [0, 1, 0] }] },
  { paragraph: 1, rect: rect(LEFT, TOP + 2 * LINE, 468, LINE), lines: [{ text: "😀 doanh số", previous: [0, 0, 1], next: [1, 0, 0] }] },
];
const NEXT: PieceSpec[] = [{ paragraph: 1, lines: [{ text: "sau", start: 10, previous: [0, 1, 0] }] }];
const texts = (page: number) => [PIECES, NEXT][page]?.map((p) => p.lines.map((l) => l.text).join(""));
const pages = document(PIECES, NEXT);
const at = (page: number, piece: number, line: number, index: number, offset = index): TextPlace => ({ page, piece, line, index, paragraph: pages(page)!.pieces[piece].paragraph, offset, start: pages(page)!.pieces[piece].lines[line].start, side: "after" });

describe("findOnPage", () => {
  const found = (query: string, o = {}) => findOnPage(pages, texts, 0, query, o).map((f) => [f.from.paragraph, f.from.offset, f.to.offset, f.rects.length]);

  it("finds over the end of a line and over a picture, and counts characters as the layout does", () => {
    expect(found("doanh")).toEqual([[0, 0, 5, 1], [1, 2, 7, 1]]);
    expect(found("doanh", { matchCase: true })).toEqual([[1, 2, 7, 1]]);
    expect(found("thu bán hàng")).toEqual([[0, 6, 19, 2]]);
    expect(findOnPage(pages, texts, 0, "số")[0].rects).toEqual([rect(LEFT + 8 * CHAR, TOP + 2 * LINE + 3, 2 * CHAR, 13)]);
    expect([found("không có"), findOnPage(pages, () => null, 0, "thu"), findOnPage(pages, texts, 5, "thu")]).toEqual([[], [], []]);
  });

  it("stays in a header row that is drawn again, as a click there does", () => {
    const row: PieceSpec[] = [{ paragraph: 1, repeated: true, lines: [{ text: "Doanh thu" }] }];
    const alone = document(null, row);
    const [f] = findOnPage(alone, () => ["Doanh thu"], 1, "thu");
    expect([f.from.page, f.from.piece, f.from.index, f.to.index, f.rects.length]).toEqual([1, 0, 6, 9, 1]);
    expect(hit(alone, 1, LEFT + 6 * CHAR + 1, TOP + LINE / 2)).toMatchObject({ page: 1, piece: 0, index: 6 });
  });

  it("ends on the line the match ends on", () => {
    const [f] = findOnPage(pages, texts, 0, "thu");
    expect([f.from.line, f.to.line]).toEqual([0, 0]);
    const [g] = findOnPage(pages, texts, 0, "bán");
    expect([g.from.line, g.from.side, g.to.line]).toEqual([1, "after", 1]);
  });

  it("takes all of a character of several parts", () => {
    const joined = document([{ paragraph: 0, lines: [{ text: "ae\u0323\u0302b", places: [[0, 72], [1, 78], [4, 84], [5, 90]] }] }]);
    expect(findOnPage(joined, () => ["ae\u0323\u0302b"], 0, "ệ")).toMatchObject([{ from: { offset: 1 }, to: { offset: 4 } }]);
  });
});

it("copies the characters between two places, with a break after each paragraph and no pictures", () => {
  const [from, to] = [at(0, 0, 0, 6), at(1, 0, 0, 3, 13)];
  const all = { text: "thu bán hàng\n😀 doanh số\nsau" };
  expect([textBetween(pages, texts, from, to), textBetween(pages, texts, to, from)]).toEqual([all, all]);
  expect(textBetween(pages, texts, at(0, 0, 0, 1), at(0, 0, 0, 4))).toEqual({ text: "oan" });
  expect(textBetween(document(PIECES, null), texts, from, at(0, 1, 0, 3))).toEqual({ text: "thu bán hàng\n😀 d" });
  expect(textBetween(document(PIECES, null), texts, from, to)).toEqual({ ask: "page", page: 1 });
});
