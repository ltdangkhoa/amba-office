// What ⌘C puts on the clipboard is the text the document has between the two ends, by its offsets: tabs, line breaks and
// every blank, nothing for a wrapped line, and nothing the pages only draw.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { graphemes } from "amba-office-render";
import type { DocxFragmentInfo, DocxPageLayout } from "./types";
import { linksBlock, pageBytes, type LineSpec, type PieceSpec } from "../text/lines.testkit";
import { END } from "./caretNav";
import { linedText } from "./linedText";
import { decodeLinkedPage } from "./textLines";
import { pasteLines, plainLines } from "./typingPaste";
import { ownCopy, withoutNumbers } from "./copiedList";
import { useWordSelection } from "./useWordSelection";
import { fragmentsOnPage } from "./wordDoc";
import { pageWithLines } from "./wordLines.testkit";
import { fakePlaced } from "./word.testkit";

const [HEADER, TEXT_BOX, FOOTNOTE] = [1, 3, 4];
const cps = (t: string) => Array.from(t).length;

/** A page of these pieces; the layout lists the text of each as the file has it. */
function open(pieces: PieceSpec[], texts = pieces.map((p) => p.lines.map((l) => l.text).join(""))) {
  const { linked } = decodeLinkedPage(pageBytes({}, pieces, linksBlock({}, pieces)));
  const frags = linked.pieces.map((q, i) => ({ page: 0, paragraph: q.paragraph, start: 0, end: cps(texts[i]), rect: q.rect, text: texts[i] }) as DocxFragmentInfo);
  const pt = linedText(linked, frags, false);
  const setting = new Map<string, string>();
  const s = useWordSelection({
    textOf: () => pt, fragmentsOf: () => frags, pageCount: () => 1, sameStory: () => true,
    setting: { save: (k: string, v: string) => void setting.set(k, v), load: (k: string) => setting.get(k) ?? null } as never,
  });
  return { s, pt, mark: () => setting.get("copiedList") ?? null };
}
const written = vi.fn(async (_: string) => {});
type Place = [line: number, index: number];
async function copied(o: ReturnType<typeof open>, a: Place, b: Place) {
  o.s.setFocus({ page: 0, line: a[0], index: a[1] }, false);
  o.s.setFocus({ page: 0, line: b[0], index: b[1] }, true);
  expect(await o.s.copy()).toBe(true);
  return written.mock.lastCall![0];
}
/** The place behind the last letter of a line. */
const last = (o: ReturnType<typeof open>, line: number): Place => [line, o.pt.lines[line].chars.length];
const all = (o: ReturnType<typeof open>) => copied(o, [0, 0], last(o, o.pt.lines.length - 1));
/** A line whose places are those of whole letters. */
function letters(text: string, more: Partial<LineSpec> = {}): LineSpec {
  let [at, x] = [0, 72];
  return { text, gaps: true, places: [[0, 72], ...graphemes(text).map((g): [number, number] => [(at += cps(g)), (x += 6)])], ...more };
}

beforeEach(() => {
  written.mockClear();
  vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText: written } });
});
afterEach(() => vi.unstubAllGlobals());

describe("copied text", () => {
  it("has the tabs, line breaks, double blanks and ends of paragraphs of the document", async () => {
    const o = open([{ paragraph: 0, lines: [{ text: " a\tb  c\n", ending: "break" }, { text: "d " }] }, { paragraph: 1, lines: [{ text: "e", top: 200 }] }]);
    expect(await all(o)).toBe(" a\tb  c\nd \ne");
  });

  it("has nothing for a wrapped line, inside a word neither", async () => {
    const o = open([{ paragraph: 0, lines: [{ text: "một " }, { text: "haiba" }, { text: "bốn" }] }]);
    expect(await all(o)).toBe("một haibabốn");
  });

  it("has a word in several formats and places as one word", async () => {
    // Letters far from each other: spaced out, no blank between them.
    const o = open([{ paragraph: 0, lines: [{ text: "abc", places: [[0, 72], [1, 100], [2, 160], [3, 170]] }] }]);
    expect(await all(o)).toBe("abc");
  });

  it("text from right to left is in its reading order", async () => {
    const he = "שלום עולם";
    const n = cps(he);
    const order = Array.from({ length: n }, (_, i) => n - 1 - i);
    const o = open([{ paragraph: 0, lines: [{ text: `${he}\tx`, gaps: true, places: [[0, 72], [n, 72 + 6 * n], [n + 1, 78 + 6 * n], [n + 2, 84 + 6 * n]], runs: [[0, Array.from({ length: n - 1 }, () => 1), order.map((k) => [6, k, k || n])]] }] }]);
    expect(await all(o)).toBe(`${he}\tx`);
  });

  it("combined emoji and accents stay whole", async () => {
    const text = "a👩‍👩‍👧 e\u0301👍🏽b";
    const o = open([{ paragraph: 0, lines: [letters(text)] }]);
    expect(await all(o)).toBe(text);
    expect(await copied(o, [0, 1], [0, 2])).toBe("👩‍👩‍👧");
  });

  it("a field is the text the file has for it", async () => {
    const o = open([{ paragraph: 0, lines: [{ text: "Trang 12 sau" }] }], ["Trang 12 sau"]);
    expect(await copied(o, [0, 6], [0, 9])).toBe("12 ");
  });

  it.each([["a header", HEADER], ["a note", FOOTNOTE], ["a text box", TEXT_BOX]])("in %s it is the same", async (_, kind) => {
    const o = open([
      { paragraph: 0, lines: [{ text: "thân" }] },
      { paragraph: 4, kind, id: 1, lines: [{ text: "x\ty " , top: 300 }, { text: "z" }] },
      { paragraph: 5, kind, id: 1, lines: [{ text: " w", top: 360 }] },
    ]);
    expect(await copied(o, [1, 0], last(o, 3))).toBe("x\ty z\n w");
  });

  it("a picture and a note's number leave nothing, a break of the page one line end", async () => {
    const o = open([{ paragraph: 0, lines: [{ text: "a\ufffcb\ufff9 c", ending: "pageBreak", breaks: true }, { text: "d" }] }]);
    expect(await all(o)).toBe("ab c\nd");
  });

  it("a page that is not read says what the layout has of it", async () => {
    const o = open([{ paragraph: 0, lines: [{ text: "a\tb " }] }]);
    const next = { page: 1, paragraph: 1, start: 0, end: 5, rect: { x: 72, y: 72, w: 90, h: 18 }, text: " c\td " } as DocxFragmentInfo;
    const own = o.pt.lines[0].laid!.frag;
    const s = useWordSelection({ textOf: (p) => (p ? null : o.pt), fragmentsOf: (p) => (p ? [next] : [own]), pageCount: () => 2, sameStory: () => true });
    s.sel.value = { anchor: { page: 0, line: 0, index: 1 }, focus: { page: 1, line: END, index: END } };
    expect(await s.copy()).toBe(true);
    expect(written.mock.lastCall![0]).toBe("\tb \n c\td ");
  });
});

describe("a word selected by a double click", () => {
  /** The kit's page, which tells where words begin. */
  const word = (lines = ["Một hai ba"]) => {
    const { layout, lists } = fakePlaced([{ x: 72, y: 72, w: 400, lines }], [], "1");
    const { linked } = decodeLinkedPage(pageWithLines(layout as DocxPageLayout, (n) => lists[n], 0));
    const frags = fragmentsOnPage(layout, 0);
    const pt = linedText(linked, frags, false);
    return { pt, mark: () => null, s: useWordSelection({ textOf: () => pt, fragmentsOf: () => frags, pageCount: () => 1 }) };
  };

  it("is copied without the blank the double click took", async () => {
    const o = word();
    expect(o.s.selectAt(0, 72 + 6 * 5 + 1, 80, 2)).toBe(true);
    expect(o.s.text.value).toBe("hai ");
    await o.s.copy();
    expect(written).toHaveBeenLastCalledWith("hai");
  });

  it("with the blank when the carets were put there", async () => {
    const o = word();
    o.s.selectAt(0, 72 + 6 * 5 + 1, 80, 2);
    expect(await copied(o, [0, 4], [0, 8])).toBe("hai ");
  });

  it("before a cut the selection is what is copied", async () => {
    const o = word();
    o.s.selectAt(0, 72 + 6 * 5 + 1, 80, 2);
    o.s.onlyWord();
    expect(o.s.text.value).toBe("hai");
    await o.s.copy();
    expect(written).toHaveBeenLastCalledWith("hai");
    // Any other selection stays.
    o.s.setFocus({ page: 0, line: 0, index: 4 }, false);
    o.s.setFocus({ page: 0, line: 0, index: 8 }, true);
    o.s.onlyWord();
    expect(o.s.text.value).toBe("hai ");
  });

  it("the blank of a line's end goes too", async () => {
    const o = word(["Một hai", "ba"]);
    o.s.selectAt(0, 72 + 6 * 5 + 1, 80, 2);
    expect(o.s.text.value).toBe("hai ");
    o.s.onlyWord();
    expect(o.s.text.value).toBe("hai");
  });
});

describe("pasted back", () => {
  const textOf = (lines: { text: string }[][]) => lines.map((l) => l.map((r) => r.text).join("")).join("\n");

  it("a copy that ends with a paragraph's end keeps it, text of other programs does not", async () => {
    const o = open([{ paragraph: 0, lines: [{ text: "a\tb " }] }, { paragraph: 1, lines: [{ text: "c", top: 200 }] }]);
    const text = await copied(o, [0, 2], [1, 0]);
    expect(text).toBe("b \n");
    expect(ownCopy(text, o.mark())).toBe(true);
    expect(textOf(plainLines(withoutNumbers(text, o.mark()), true))).toBe(text);
    expect(ownCopy("khác\n", o.mark())).toBe(false);
    expect(textOf(pasteLines("khác\n"))).toBe("khác");
  });
});
