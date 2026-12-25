// Caret positions and moves of the Word page view, on synthetic pages.
import { describe, expect, it, vi } from "vitest";
import { textOnPage } from "./wordLines.testkit";
import { caretBox, caretParagraphOffset, docEdge, hitCaret, lineEdge, stepChar, stepLine, stepWord, type CaretNav, type DocCaret } from "./caretNav";
import { CHAR_W, fakeDocument, type FakeParagraph } from "./word.testkit";

const X0 = 72;
/** Middle of line `l` of a page (the kit lays one paragraph per 18 pt line from y 72). */
const lineY = (l: number) => 72 + 18 * l + 9;

function navOf(paras: FakeParagraph[], loaded?: number[]) {
  const doc = fakeDocument(paras);
  const nav: CaretNav = {
    textOf: (p) => (doc.lists[p] && (!loaded || loaded.includes(p)) ? textOnPage(doc.layout, doc.lists, p) : null),
    pageCount: () => doc.lists.length,
  };
  return { doc, nav };
}
const at = (page: number, line: number, index: number): DocCaret => ({ page, line, index });

describe("caretNav: hit-testing", () => {
  it("a click lands on the nearest character boundary of the nearest line", () => {
    const { nav } = navOf([{ text: "Doanh thu" }, { text: "tăng" }]);
    // Left of a character's middle: before it; right of it: after it.
    expect(hitCaret(nav, 0, X0 + 2 * CHAR_W + 2, lineY(0))).toEqual(at(0, 0, 2));
    expect(hitCaret(nav, 0, X0 + 2 * CHAR_W + 4, lineY(0))).toEqual(at(0, 0, 3));
    // Far right of a line: its end; left of the margin: its start; below the text: last line.
    expect(hitCaret(nav, 0, 500, lineY(1))).toEqual(at(0, 1, 4));
    expect(hitCaret(nav, 0, 10, lineY(0))).toEqual(at(0, 0, 0));
    expect(hitCaret(nav, 0, X0 + 1, 700)).toEqual(at(0, 1, 0));
    const box = caretBox(nav.textOf(0), at(0, 0, 3))!;
    expect(box.x).toBe(X0 + 3 * CHAR_W);
    expect(box.y).toBeLessThan(72 + 13);
    expect(box.h).toBeGreaterThan(10);
  });
});

describe("caretNav: keys", () => {
  it("←/→ step one grapheme: a Vietnamese letter with combining marks is one step", () => {
    // "Việt" with the marks decomposed: V i e U+0302 U+0323 t, four graphemes.
    const { nav } = navOf([{ text: "Việt nam" }, { text: "hai" }]);
    expect(stepChar(at(0, 0, 2), 1, nav)).toEqual(at(0, 0, 3));
    expect(nav.textOf(0)!.lines[0].chars[2].ch).toBe("ệ");
    expect(stepChar(at(0, 0, 3), -1, nav)).toEqual(at(0, 0, 2));
    // A line's end and the next line's start are one step apart, both ways.
    expect(stepChar(at(0, 0, 8), 1, nav)).toEqual(at(0, 1, 0));
    expect(stepChar(at(0, 1, 0), -1, nav)).toEqual(at(0, 0, 8));
    // The document's ends stay put.
    expect(stepChar(at(0, 0, 0), -1, nav)).toEqual(at(0, 0, 0));
    expect(stepChar(at(0, 1, 3), 1, nav)).toEqual(at(0, 1, 3));
  });

  it("⌥←/⌥→ move by word, over punctuation, spaces and line ends", () => {
    const { nav } = navOf([{ text: "Doanh thu, don’t tăng." }, { text: "Chi phí" }]);
    expect(stepWord(at(0, 0, 0), 1, nav)).toEqual(at(0, 0, 5));
    expect(stepWord(at(0, 0, 5), 1, nav)).toEqual(at(0, 0, 9));
    expect(stepWord(at(0, 0, 9), 1, nav)).toEqual(at(0, 0, 16)); // "don’t" is one word
    expect(stepWord(at(0, 0, 21), 1, nav)).toEqual(at(0, 1, 3)); // over "." and the line end
    expect(stepWord(at(0, 1, 3), -1, nav)).toEqual(at(0, 1, 0));
    expect(stepWord(at(0, 1, 0), -1, nav)).toEqual(at(0, 0, 17));
    expect(stepWord(at(0, 0, 3), -1, nav)).toEqual(at(0, 0, 0));
  });

  it("Home/End and ⌘←/⌘→ go to the line's ends; ⌘↑/⌘↓ to the document's", () => {
    const { nav } = navOf([{ text: "một" }, { text: "hai ba" }, { text: "bốn", pageBreak: true }, { text: "năm sáu" }]);
    expect(lineEdge(at(0, 1, 2), 1, nav)).toEqual(at(0, 1, 6));
    expect(lineEdge(at(0, 1, 2), -1, nav)).toEqual(at(0, 1, 0));
    expect(docEdge(-1, nav)).toEqual(at(0, 0, 0));
    expect(docEdge(1, nav)).toEqual(at(1, 1, 7));
  });

  it("↑/↓ keep the column over a short line (sticky x) and cross page breaks", () => {
    const { nav } = navOf([{ text: "abcdefghij" }, { text: "abc" }, { text: "abcdefghij" }, { text: "klmnopqrst", pageBreak: true }]);
    const x = X0 + 8 * CHAR_W;
    const a = stepLine(at(0, 0, 8), 1, x, nav);
    expect(a).toEqual(at(0, 1, 3));
    const b = stepLine(a, 1, x, nav);
    expect(b).toEqual(at(0, 2, 8));
    const c = stepLine(b, 1, x, nav);
    expect(c).toEqual(at(1, 0, 8));
    expect(stepLine(c, -1, x, nav)).toEqual(at(0, 2, 8));
    // From the first line up: its start; from the last line down: its end.
    expect(stepLine(at(0, 0, 4), -1, x, nav)).toEqual(at(0, 0, 0));
    expect(stepLine(c, 1, x, nav)).toEqual(at(1, 0, 10));
  });

  it("a page whose text is not decoded yet keeps a pending caret, clamped later", () => {
    const paras = [{ text: "một" }, { text: "hai", pageBreak: true }];
    const { nav } = navOf(paras, [0]);
    // A key stays and names the page it needs.
    const missing = vi.fn();
    expect(stepChar(at(0, 0, 3), 1, { ...nav, missing })).toEqual(at(0, 0, 3));
    expect(missing).toHaveBeenLastCalledWith(1);
    expect(stepChar(at(1, 0, 0), 1, nav)).toEqual(at(1, 0, 0));
    const end = docEdge(1, nav);
    expect(end.page).toBe(1);
    expect(docEdge(1, navOf(paras).nav)).toEqual(at(1, 0, 3));
  });

  it("maps a caret to the layout's paragraph and code-point offset (for W3a)", () => {
    const { doc, nav } = navOf([{ text: "Doanh thu" }, { text: "Việt nam" }]);
    const frags = doc.layout.fragments;
    expect(caretParagraphOffset(nav.textOf(0), { line: 1, index: 3 }, frags)).toEqual({ paragraph: 1, offset: 5 });
    expect(caretParagraphOffset(nav.textOf(0), { line: 0, index: 9 }, frags)).toEqual({ paragraph: 0, offset: 9 });
  });
});
