// The page's text taken from the lines Rust sent: its carets, offsets and copied text are theirs.
import { describe, expect, it, vi } from "vitest";
import type { DocxPageLayout } from "./types";
import { caretX, docEdge, sameCaret, stepChar, stepLine, type CaretNav } from "./caretNav";
import { linedText } from "./linedText";
import { caretAt, inStory, rangeRects } from "./pageText";
import { caretToOffset, offsetToCaret } from "./paraOffset";
import { decodeLinkedPage } from "./textLines";
import { fragmentsOnPage } from "./wordDoc";
import { useWordSelection } from "./useWordSelection";
import { pageWithLines } from "./wordLines.testkit";
import { CHAR_W, fakePlaced } from "./word.testkit";

const LINES = [
  { x: 72, y: 72, w: 400, lines: ["Một hai ba bốn", "năm sáu"] },
  { x: 72, y: 126, w: 400, lines: ["Cuối"] },
];
function open(paras = LINES) {
  const { layout, lists } = fakePlaced(paras, [], "1");
  const page = decodeLinkedPage(pageWithLines(layout as DocxPageLayout, (n) => lists[n], 0)).linked;
  const frags = fragmentsOnPage(layout, 0);
  return { pt: linedText(page, frags, false), frags, page };
}

describe("linedText", () => {
  it("has the lines, letters and places Rust sent, the space of a wrap at the upper line's end", () => {
    const { pt, page } = open();
    expect(pt.lines.map((l) => l.text)).toEqual(["Một hai ba bốn ", "năm sáu", "Cuối"]);
    expect(pt.lined?.first).toEqual([0, 2]);
    pt.lines.forEach((l) => expect(l.chars.length + 1).toBe(l.laid!.offsets.length));
    expect(caretX(pt.lines[1], 3)).toBeCloseTo(page.pieces[0].lines[1].xs[3], 3);
  });

  it("a caret and its offset are one place both ways; a wrap has one offset on two lines", () => {
    const { pt, frags } = open();
    for (const [line, index] of [[0, 0], [0, 7], [1, 0], [1, 4], [2, 2]]) {
      const at = caretToOffset(pt, { line, index }, frags)!;
      expect(offsetToCaret(pt, frags, at.paragraph, at.offset)).toEqual({ line, index });
    }
    expect(caretToOffset(pt, { line: 0, index: 15 }, frags)).toEqual(caretToOffset(pt, { line: 1, index: 0 }, frags));
  });

  it("one key passes a wrap; up and down keep the column", () => {
    const { pt } = open();
    const nav: CaretNav = { textOf: () => pt, pageCount: () => 1 };
    expect(stepChar({ page: 0, line: 0, index: 14 }, 1, nav)).toMatchObject({ line: 1, index: 0 });
    expect(stepChar({ page: 0, line: 1, index: 0 }, -1, nav)).toMatchObject({ line: 0, index: 14 });
    const down = stepLine({ page: 0, line: 0, index: 4 }, 1, 72 + 4 * CHAR_W, nav);
    expect(down).toMatchObject({ line: 1, index: 4 });
    expect(sameCaret(stepLine(down, -1, 72 + 4 * CHAR_W, nav), { page: 0, line: 0, index: 4 })).toBe(true);
    expect(docEdge(1, nav)).toMatchObject({ page: 0, line: 2 });
  });

  it("a line break is copied, though no place stands behind it", () => {
    const { pt, frags, page } = open([{ x: 72, y: 72, w: 400, lines: ["Một\n", "hai"] }]);
    // As Rust sends it: the break is a character of the upper line, which has no place for it.
    frags[0].text = "Một\nhai";
    const [upper, lower] = page.pieces[0].lines;
    Object.assign(upper, { start: 0, end: 4, offsets: Int32Array.of(0, 1, 2, 3), xs: Float32Array.of(72, 78, 84, 90), ending: "break" });
    Object.assign(lower, { start: 4, end: 7, offsets: Int32Array.of(4, 5, 6, 7), xs: Float32Array.of(72, 78, 84, 90) });
    const again = linedText(page, [...frags], false);
    expect(pt.lines).toHaveLength(2);
    const s = useWordSelection({ textOf: () => again, fragmentsOf: () => frags, pageCount: () => 1 });
    s.setFocus({ page: 0, line: 0, index: 1 }, false);
    s.setFocus({ page: 0, line: 1, index: 2 }, true);
    expect(s.text.value).toBe("ột\nha");
    s.setFocus({ page: 0, line: 0, index: 3 }, true);
    expect(s.text.value).toBe("ột");
  });

  it("a click, the boxes of a selection and the copied text", () => {
    const { pt, frags } = open();
    expect(caretAt(pt, 72 + 4 * CHAR_W + 1, 80)).toEqual({ line: 0, index: 4 });
    const [a, b] = [{ line: 0, index: 11 }, { line: 2, index: 2 }];
    expect(rangeRects(pt, a, b)).toHaveLength(3);
    const s = useWordSelection({ textOf: () => pt, fragmentsOf: () => frags, pageCount: () => 1 });
    s.setFocus({ page: 0, ...b }, false);
    s.setFocus({ page: 0, ...a }, true);
    expect(s.text.value).toBe("bốn năm sáu\nCu");
    expect(inStory(pt, a, b)).toBe(b);
  });

  it("what is selected is copied letter by letter: a word with its blank, one blank, over a wrap", async () => {
    const { pt, frags } = open();
    const writeText = vi.fn(async (_: string) => {});
    vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
    const s = useWordSelection({ textOf: () => pt, fragmentsOf: () => frags, pageCount: () => 1 });
    for (const [a, b, text] of [
      [[0, 0], [0, 4], "Một "],
      [[0, 3], [0, 4], " "],
      [[0, 10], [1, 4], " bốn năm "],
      [[0, 14], [1, 0], " "],
      [[1, 7], [2, 0], "\n"],
    ] as const) {
      s.setFocus({ page: 0, line: a[0], index: a[1] }, false);
      s.setFocus({ page: 0, line: b[0], index: b[1] }, true);
      expect(await s.copy()).toBe(true);
      expect(writeText).toHaveBeenLastCalledWith(text);
    }
    vi.unstubAllGlobals();
  });

  it("asks for a page that is not read instead of stepping past it", () => {
    const { pt, page } = open();
    // The kit links to the next page only when it has text: here the link is written by hand.
    page.pieces[1].links[0].down = [{ page: 1, piece: 0, line: 0, from: -Infinity }];
    const asked: number[] = [];
    const at = { page: 0, line: 2, index: 1 };
    expect(stepLine(at, 1, 80, { textOf: (p) => (p ? null : pt), pageCount: () => 2, missing: (p) => asked.push(p as number) })).toBe(at);
    expect(asked).toEqual([1]);
  });
});
