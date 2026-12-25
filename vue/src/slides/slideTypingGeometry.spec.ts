// Typing: caret and offset geometry from the laid-out lines, words, code points.
import { describe, expect, it } from "vitest";
import type { SlideTextInfo } from "./types";
import { neighbourCell, type Cell } from "./slideCellNav";
import { fakeDeck, withLines } from "./slides.testkit";
import { paragraphsOf, type SlideParagraph } from "./slideText";
import { caretAt, caretOn, caretRect, cpIndex, isEditable, moveVertical, refusalKey, sameBody, u16Index, wordRange } from "./slideTyping";

function line(start: number, text: string, y: number, paragraph = 0): SlideTextInfo {
  const chars = Array.from(text);
  return {
    slide: 0,
    shape: "2",
    paragraph,
    shapePara: paragraph,
    start,
    text,
    rect: { x: 100, y, w: chars.length * 10, h: 20 },
    carets: chars.map((_, i): [number, number] => [start + i, 100 + i * 10]).concat([[start + chars.length, 100 + chars.length * 10]]),
  };
}
const paragraphs = (texts: SlideTextInfo[]) => paragraphsOf(withLines({ ...fakeDeck([{ title: "" }]).layout, texts }));
/** Three lines; the first two go on. */
const para: SlideParagraph = paragraphs([line(0, "Xin ", 50), line(4, "chào bạn ", 70), line(13, "nhé", 90)])[0];
/** The same as turned text: no carets, no lines to look in. */
const turned: SlideParagraph = { ...para, lined: undefined };

/** A paragraph with a line break at each `|`: a line every 20 points from y 50. */
const broken = (text: string): SlideParagraph => {
  let start = 0;
  return paragraphs(text.split("|").map((t, i) => {
    const l = line(start, t, 50 + 20 * i);
    start += Array.from(t).length + 1;
    return l;
  }))[0];
};
const asTurned = (p: SlideParagraph): SlideParagraph => ({ ...p, lined: undefined });

describe("slide typing helpers", () => {
  it("a paragraph is editable only with a shape paragraph and a numeric shape id", () => {
    expect(isEditable(para)).toBe(true);
    expect(isEditable({ ...para, shapePara: null })).toBe(false);
    expect(isEditable({ ...para, editShape: "group" })).toBe(false);
    // A group's child and a table cell are addressed by their own body.
    expect(isEditable({ ...para, shape: "9", editShape: "11" })).toBe(true);
    expect(sameBody({ ...para, editShape: "7", cell: [1, 0] }, 7, [1, 0])).toBe(true);
    expect(sameBody({ ...para, editShape: "7", cell: [1, 0] }, 7, [0, 1])).toBe(false);
    expect(sameBody(para, 2, null)).toBe(true);
  });

  it("maps a point to the nearest place and a place to a caret rectangle", () => {
    expect(caretAt(para, 123, 55)).toMatchObject({ offset: 2, side: "after" });
    expect(caretAt(para, 123, 75)).toMatchObject({ offset: 6, side: "after" });
    expect(caretAt(para, 999, 95)).toMatchObject({ offset: 16 });
    expect(caretRect(para, 2)).toEqual({ x: 120, y: 50, w: 0, h: 20 });
    expect(caretRect(para, 6)).toEqual({ x: 120, y: 70, w: 0, h: 20 });
    expect(caretRect(para, 16)).toEqual({ x: 130, y: 90, w: 0, h: 20 });
  });

  it("the end of a line and the start of the next are one offset with two places", () => {
    expect(caretAt(para, 999, 55)).toMatchObject({ offset: 4, side: "before" });
    expect(caretAt(para, 90, 75)).toMatchObject({ offset: 4, side: "after" });
    expect(caretRect(para, 4, "before")).toEqual({ x: 140, y: 50, w: 0, h: 20 });
    expect(caretRect(para, 4, "after")).toEqual({ x: 100, y: 70, w: 0, h: 20 });
  });

  it("ArrowUp and ArrowDown keep the x over a short line and stop at the ends", () => {
    const down = moveVertical(para, { offset: 0, side: "after" }, 1, 100)!;
    expect(down).toMatchObject({ offset: 4, side: "after" });
    expect(moveVertical(para, down, 1, 100)).toMatchObject({ offset: 13, side: "after" });
    const short = moveVertical(para, { offset: 11, side: "after" }, 1, 170)!;
    expect(short).toMatchObject({ offset: 16 });
    expect(moveVertical(para, short, -1, 170)).toMatchObject({ offset: 11 });
    expect(moveVertical(para, { offset: 2, side: "after" }, -1, 120)).toBeNull();
    expect(moveVertical(para, { offset: 14, side: "after" }, 1, 110)).toBeNull();
  });

  it("the last line does not go on into the next paragraph of the shape by itself", () => {
    const [first, second] = paragraphs([line(0, "Một", 50), line(0, "Hai", 70, 1)]);
    expect(moveVertical(first, { offset: 1, side: "after" }, 1, 110)).toBeNull();
    expect(caretOn(second, 0, 110)).toMatchObject({ offset: 1, side: "after" });
  });

  it("turned text is taken line by line", () => {
    expect(caretAt(turned, 105, 55)).toEqual({ offset: 0, side: "after" });
    expect(caretAt(turned, 138, 55)).toEqual({ offset: 4, side: "before" });
    expect(caretRect(turned, 4, "before")).toEqual({ x: 140, y: 50, w: 0, h: 20 });
    expect(caretRect(turned, 4)).toEqual({ x: 100, y: 70, w: 0, h: 20 });
    expect(moveVertical(turned, { offset: 4, side: "after" }, 1, 100)).toEqual({ offset: 13, side: "after" });
  });

  it("finds the word at a point: Vietnamese letters, whole amounts, without the space after it", () => {
    const p = paragraphs([line(0, "Kết quả, tăng 1.234,5 tỷ", 50)])[0];
    const at = (i: number) => wordRange(p, 100 + i * 10 + 2, 60);
    expect(at(1)).toEqual([0, 3]);
    expect(at(5)).toEqual([4, 7]);
    expect(at(7)).toEqual([7, 8]);
    expect(at(17)).toEqual([14, 21]);
    // On the space between: the word before it.
    expect(at(3)).toEqual([0, 3]);
    expect(wordRange(turned, 105, 55)).toEqual([0, 3]);
  });

  it("a double click never takes a line break: on an empty line it is a caret there", () => {
    for (const as of [(p: SlideParagraph) => p, asTurned]) {
      expect(wordRange(as(broken("Một||Hai")), 100, 80)).toEqual([4, 4]);
      expect(wordRange(as(broken("Một||Hai")), 105, 100)).toEqual([5, 8]);
      expect(wordRange(as(broken("Một|")), 100, 80)).toEqual([4, 4]);
      expect(wordRange(as(broken("|Hai")), 100, 60)).toEqual([0, 0]);
      expect(wordRange(as(broken("")), 100, 60)).toEqual([0, 0]);
    }
    // The blanks at the start of a line, and those that are all of it.
    expect(wordRange(broken("A|  B"), 105, 80)).toEqual([2, 4]);
    expect(wordRange(broken("A|  |B"), 105, 80)).toEqual([2, 4]);
    // Right of the middle of a turned line: its last word.
    expect(wordRange(asTurned(broken("Một|Hai ba|B")), 159, 80)).toEqual([8, 10]);
    expect(wordRange(turned, 138, 55)).toEqual([0, 3]);
  });

  it("turned text: the caret at a line break is at the end of its line", () => {
    const p = asTurned(broken("Một||Hai"));
    const ys = (side: "before" | "after") => [0, 3, 4, 5, 8].map((offset) => caretRect(p, offset, side).y);
    expect(ys("after")).toEqual([50, 50, 70, 90, 90]);
    expect(ys("before")).toEqual([50, 50, 70, 90, 90]);
    expect(caretRect(p, 3)).toEqual({ x: 130, y: 50, w: 0, h: 20 });
    // ↓ and ↑ go to each line in turn.
    const down = moveVertical(p, { offset: 3, side: "after" }, 1, 100)!;
    expect(down.offset).toBe(4);
    expect(moveVertical(p, down, 1, 100)).toMatchObject({ offset: 5 });
    expect(moveVertical(p, { offset: 5, side: "after" }, -1, 100)).toMatchObject({ offset: 4 });
    expect(moveVertical(p, down, -1, 100)).toMatchObject({ offset: 0 });
  });

  it("↑ and ↓ stay in the column at a cell over several rows", () => {
    // Column 1 of rows 1 and 2 is one cell; (3,0) reaches over columns 0 and 1.
    const boxes: Record<string, number[]> = { "0,0": [0, 0, 100, 20], "0,1": [100, 0, 100, 20], "1,0": [0, 20, 100, 20], "1,1": [100, 20, 100, 40], "2,0": [0, 40, 100, 20], "3,0": [0, 60, 200, 20], "4,0": [0, 80, 100, 20], "4,1": [100, 80, 100, 20] };
    const cells = Object.keys(boxes).map((k) => k.split(",").map(Number) as Cell);
    const boxOf = (c: Cell) => { const [x, y, w, h] = boxes[String(c)]; return { x, y, w, h }; };
    const go = (from: Cell, move: "up" | "down", x: number) => neighbourCell(cells, from, move, { x, boxOf });
    expect(go([3, 0], "up", 150)).toEqual([1, 1]);
    expect(go([3, 0], "up", 50)).toEqual([2, 0]);
    expect(go([1, 1], "down", 150)).toEqual([3, 0]);
    expect(go([1, 1], "up", 150)).toEqual([0, 1]);
    expect(go([3, 0], "down", 150)).toEqual([4, 1]);
    // Beside the text of its cell the caret is still in its column.
    expect(go([4, 1], "up", 99)).toEqual([3, 0]);
    expect(go([0, 1], "up", 150)).toBeNull();
  });

  it("converts between UTF-16 and code point offsets", () => {
    const s = "a😀b";
    expect(cpIndex(s, 3)).toBe(2);
    expect(u16Index(s, 2)).toBe(3);
  });

  it("names a notice for every refusal", () => {
    expect(refusalKey("field")).toBe("slides_text_refused_field");
    expect(refusalKey("frame")).toBe("slides_text_refused_frame");
    expect(refusalKey("unsupported")).toBe("slides_text_refused_unsupported");
  });
});
