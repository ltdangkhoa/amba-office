// Document text, find and targets of the Word page view, and page text selection.
import { describe, expect, it } from "vitest";
import type { DocxPageLayout } from "./types";
import { cpIndex, findInDocument, paragraphTexts, resolveWordTarget } from "./wordDoc";
import { caretAt, charAt, findOnPage, matchesAround, paragraphAt, wordAt, wordWithSpace, type Caret, type PageText } from "./pageText";
import { textOnPage } from "./wordLines.testkit";
import { CHAR_W, fakeDocument, fakeReport } from "./word.testkit";

describe("wordDoc", () => {
  it("rebuilds paragraph text from fragments split over pages and repeated header rows", () => {
    const rect = { x: 0, y: 0, w: 100, h: 10 };
    const layout: DocxPageLayout = {
      fileVersion: "1:1",
      pageCount: 2,
      pages: [],
      headings: [],
      paragraphCount: 2,
      truncated: false,
      fragments: [
        { paragraph: 0, page: 0, rect, start: 0, end: 6, text: "Doanh " },
        { paragraph: 0, page: 1, rect, start: 6, end: 9, text: "thu" },
        { paragraph: 1, page: 0, rect, start: 0, end: 4, text: "Năm " },
        { paragraph: 1, page: 1, rect, start: 0, end: 4, text: "Năm " },
      ],
    };
    const texts = paragraphTexts(layout);
    expect(texts.get(0)?.text).toBe("Doanh thu");
    expect(texts.get(1)?.text).toBe("Năm ");
    const hits = findInDocument(layout, "THU");
    expect(hits).toEqual([{ paragraph: 0, start: 6, end: 9, page: 1, y: 0 }]);
  });

  it("finds all of 200,000 matches in one paragraph, each on its page", () => {
    const rect = { x: 0, y: 0, w: 100, h: 10 };
    // A letter of two UTF-16 units before each match; 1,000 pieces on as many pages.
    const fragments = Array.from({ length: 1_000 }, (_, k) => ({ paragraph: 0, page: k, rect, start: k * 400, end: k * 400 + 400, text: "𝐀b".repeat(200) }));
    const layout: DocxPageLayout = { fileVersion: "1:1", pageCount: 1_000, pages: [], headings: [], paragraphCount: 1, truncated: false, fragments };
    const from = performance.now();
    const hits = findInDocument(layout, "b");
    expect(performance.now() - from).toBeLessThan(5_000);
    expect(hits).toHaveLength(200_000);
    expect(hits[150_123]).toEqual({ paragraph: 0, start: 300_247, end: 300_248, page: 750, y: 0 });
  });

  it("counts code points, not UTF-16 units", () => {
    expect(cpIndex("𝐀b", 2)).toBe(1);
    expect(cpIndex("ab", 1)).toBe(1);
  });

  it("resolves a quote spanning two paragraphs to the first one's page", () => {
    const { layout } = fakeDocument(fakeReport(3));
    const place = resolveWordTarget(layout, { kind: "quote", quote: "đoạn 3: doanh thu tăng. Phần 2" });
    expect(place && place !== "unsupported" && place.page).toBe(0);
    expect(place && place !== "unsupported" && place.marks.map((m) => m.page)).toEqual([0, 1]);
    expect(resolveWordTarget(layout, { kind: "paragraph", paragraph: 999 })).toBeNull();
    expect(resolveWordTarget(layout, { kind: "slide", slide: 1 })).toBe("unsupported");
  });
});

/** The letters between two carets of one line. */
const between = (pt: PageText, [a, b]: [Caret, Caret]) => pt.lines[a.line].chars.slice(a.index, b.index).map((c) => c.ch).join("");

describe("pageText", () => {
  it("finds text exactly", () => {
    const { layout, lists } = fakeDocument([{ text: "Một hai ba" }, { text: "bốn năm" }]);
    const pt = textOnPage(layout, lists);
    expect(pt.lines.map((l) => l.text)).toEqual(["Một hai ba", "bốn năm"]);
    const hits = findOnPage(pt, "HAI");
    expect(hits).toHaveLength(1);
    expect(hits[0].rects[0].x).toBeCloseTo(72 + 4 * CHAR_W);
    expect(hits[0].rects[0].w).toBeCloseTo(3 * CHAR_W);
    expect(caretAt(pt, 72 + 3 * CHAR_W + 1, 72 + 18 + 9)).toEqual({ line: 1, index: 3 });
  });
});

it("marks the matches around the current one where a page has too many", () => {
  const { layout, lists } = fakeDocument([{ text: "ab".repeat(30) }]);
  const pt = textOnPage(layout, lists);
  const numbers = (current: number) => matchesAround(pt, "b", {}, current, 30).map((m) => m.n);
  expect(matchesAround(pt, "b", {}, 7, 30)[7].match).toEqual(findOnPage(pt, "b")[7]);
  const many = fakeDocument([{ text: "b".repeat(5_000) }]);
  const long = textOnPage(many.layout, many.lists);
  const marked = (current: number) => matchesAround(long, "b", {}, current).map((m) => m.n);
  expect([numbers(0).length, marked(-1)[0], marked(-1).length]).toEqual([30, 0, 2_000]);
  expect([marked(2_500)[0], marked(2_500).length]).toEqual([1_500, 2_000]);
  expect([marked(4_999)[0], marked(4_999).at(-1)]).toEqual([3_000, 4_999]);
});

describe("pageText: word/paragraph picks", () => {
  it("double click picks the word, triple click the paragraph's lines on the page", () => {
    const { layout, lists } = fakeDocument([{ text: "Doanh thu tăng, lợi nhuận giảm" }, { text: "Chi phí don’t" }]);
    const pt = textOnPage(layout, lists);
    const at = (line: number, ch: number) => charAt(pt, 72 + ch * CHAR_W + 1, 72 + 18 * line + 9)!;
    expect(between(pt, wordAt(pt, at(0, 11)))).toBe("tăng");
    expect(between(pt, wordAt(pt, at(0, 14)))).toBe(",");
    expect(between(pt, wordAt(pt, at(1, 9)))).toBe("don’t");
    expect(between(pt, paragraphAt(pt, at(1, 2), layout.fragments))).toBe("Chi phí don’t");
    const amount = fakeDocument([{ text: "Giá 1.234,5 đồng" }]);
    const line = textOnPage(amount.layout, amount.lists);
    expect(between(line, wordAt(line, { line: 0, index: 7 }))).toBe("1.234,5");
    // Past the end of a line: its last character.
    expect(charAt(pt, 600, 72 + 9)).toEqual({ line: 0, index: 29 });
  });

  it("double click takes the space after a word, but not at a paragraph's end or before punctuation (WH-9)", () => {
    const { layout, lists } = fakeDocument([{ text: "Thời hạn thực hiện, xong" }, { text: "Cuối cùng " }, { text: "Hết" }]);
    const pt = textOnPage(layout, lists);
    const at = (line: number, ch: number) => charAt(pt, 72 + ch * CHAR_W + 1, 72 + 18 * line + 9)!;
    const pick = (line: number, ch: number) => {
      const [a, b] = wordWithSpace(pt, at(line, ch), layout.fragments);
      return pt.lines[line].chars.slice(a.index, b.index).map((c) => c.ch).join("");
    };
    expect(pick(0, 10)).toBe("thực ");
    expect(pick(0, 1)).toBe("Thời ");
    // Before a comma there is no space; the last word of the paragraph has none to take.
    expect(pick(0, 15)).toBe("hiện");
    expect(pick(0, 21)).toBe("xong");
    // A trailing space ends the paragraph: not taken.
    expect(pick(1, 7)).toBe("cùng");
  });
});
