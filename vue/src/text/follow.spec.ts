// Keys along the links of pages written by hand. The numbers are those of the caret model in Rust for
// the same pages.
import { describe, expect, it } from "vitest";
import { textBetween } from "./find";
import { lineEdge, stepChar, stepLine, stepWord, wordUnder, type Dir } from "./follow";
import { caretBar, isAsk, type Answer, type LinkedPages, type TextPlace } from "./lines";
import { CHAR, document, LEFT, LINE, mid, rect, short, TOP, type LineSpec, type PieceSpec } from "./lines.testkit";

const FWD: Dir = "forward";
const BACK: Dir = "back";
const at = (pages: LinkedPages, page: number, piece: number, line: number, index: number): TextPlace => {
  const p = pages(page)!.pieces[piece];
  const l = p.lines[line];
  const before = index === l.offsets.length - 1 && (l.ending === "wrap" || l.ending === "pageBreak");
  return { page, piece, line, index, paragraph: p.paragraph, offset: l.offsets[index], start: l.start, side: before ? "before" : "after" };
};
const place = (a: Answer<TextPlace>) => {
  if (isAsk(a)) throw new Error(JSON.stringify(a));
  return a;
};

/** Two pages: a paragraph with a wrap and a line break, an empty one, and one that goes on on the next page. */
const DOC: PieceSpec[][] = [
  [
    { paragraph: 0, lines: [{ text: "Một hai " }, { text: "ba\n", ending: "break" }, { text: "bốn", next: [0, 1, 0], down: [[0, 1, 0]] }] },
    { paragraph: 1, rect: rect(LEFT, TOP + 3 * LINE, 468, LINE), lines: [{ text: "", up: [[0, 0, 2]], previous: [0, 0, 2], next: [0, 2, 0], down: [[0, 2, 0]] }] },
    { paragraph: 2, rect: rect(LEFT, TOP + 4 * LINE, 468, LINE), lines: [{ text: "sang ", ending: "wrap", up: [[0, 1, 0]], previous: [0, 1, 0], next: [1, 0, 0], joinsNext: true, down: [[1, 0, 0]] }] },
  ],
  [{ paragraph: 2, lines: [{ text: "trang", start: 5, up: [[0, 2, 0]], previous: [0, 2, 0], joinsPrevious: true }] }],
];

describe("a link to a line that its page does not have", () => {
  it("is asked of the layout by every lookup, and nothing throws", () => {
    for (const target of [[1, 7, 0], [1, 0, 7]] as [number, number, number][]) {
      const pages = document(
        [{ paragraph: 0, lines: [{ text: "ab", ending: "wrap", next: target, joinsNext: true, down: [target], up: [target], previous: target, marks: [[0, 0]] }] }],
        [{ paragraph: 1, lines: [{ text: "c" }] }],
      );
      const [start, end] = [at(pages, 0, 0, 0, 0), at(pages, 0, 0, 0, 2)];
      const ask = { ask: "step" };
      expect([stepChar(pages, end, FWD), stepChar(pages, start, BACK), stepWord(pages, end, FWD), stepLine(pages, start, FWD, 72), stepLine(pages, start, BACK, 72)]).toEqual(Array(5).fill(ask));
      expect(wordUnder(pages, 0, LEFT + 1, mid(0))).toEqual(ask);
      expect(textBetween(pages, () => ["ab"], start, at(pages, 1, 0, 0, 1))).toEqual(ask);
      const gone = { ...start, piece: target[1], line: target[2] };
      expect([stepChar(pages, gone, FWD), lineEdge(pages, gone, FWD), stepLine(pages, gone, FWD, 72), caretBar(pages, gone)]).toEqual(Array(4).fill(ask));
    }
  });
});

describe("a step by character", () => {
  it("walks over every place once and back the same way", () => {
    const pages = document(...DOC);
    const [first, last] = [at(pages, 0, 0, 0, 0), at(pages, 1, 0, 0, 5)];
    const walk = (from: TextPlace, dir: Dir) => {
      const out = [from];
      for (let p = from; ; ) {
        const next = place(stepChar(pages, p, dir));
        if (JSON.stringify(next) === JSON.stringify(p)) return out;
        out.push((p = next));
      }
    };
    const there = walk(first, FWD);
    expect(there.map((p) => [p.paragraph, p.offset])).toEqual([...Array.from({ length: 15 }, (_, i) => [0, i]), [1, 0], ...Array.from({ length: 11 }, (_, i) => [2, i])]);
    expect(there.at(-1)).toEqual(last);
    expect(walk(last, BACK).reverse()).toEqual(there);
    // The end of a line that wraps is passed with the start of the next one, from either.
    expect(there.filter((p) => p.side === "before")).toEqual([]);
    expect(short(stepChar(pages, at(pages, 0, 0, 0, 8), FWD))).toEqual([0, 0, 9]);
    expect(short(stepChar(pages, at(pages, 0, 0, 0, 8), BACK))).toEqual([0, 0, 7]);
    expect(short(stepChar(pages, at(pages, 0, 0, 1, 0), BACK))).toEqual([0, 0, 7]);
  });

  it("stops on both sides of a page break in a paragraph", () => {
    const pages = document([{ paragraph: 0, lines: [{ text: "a", ending: "pageBreak", next: [1, 0, 0] }] }], [{ paragraph: 0, lines: [{ text: "b", start: 1, previous: [0, 0, 0] }] }]);
    const end = place(stepChar(pages, at(pages, 0, 0, 0, 0), FWD));
    const start = place(stepChar(pages, end, FWD));
    expect([end.side, end.page, start.side, start.page, start.offset]).toEqual(["before", 0, "after", 1, 1]);
    expect(stepChar(pages, start, BACK)).toEqual(end);
  });

  it("goes by offset in right-to-left text", () => {
    const line: LineSpec = { text: "a שלום b", gaps: true, places: [[0, 72], [1, 78], [2, 84], [6, 108], [7, 114], [8, 120]], runs: [[2, [1, 1, 1], [[6, 3, 3], [6, 2, 2], [6, 1, 1], [6, 0, 4]]]], marks: [[0, 6], [1, 5], [2, 6], [6, 5], [7, 6], [8, 5]] };
    const pages = document([{ paragraph: 0, lines: [line] }]);
    let p = at(pages, 0, 0, 0, 1);
    const seen: number[] = [];
    for (let i = 0; i < 6; i++) seen.push((p = place(stepChar(pages, p, FWD))).offset);
    expect(seen).toEqual([2, 3, 4, 5, 6, 7]);
    expect([short(stepWord(pages, at(pages, 0, 0, 0, 1), FWD)), short(stepWord(pages, at(pages, 0, 0, 0, 5), BACK))]).toEqual([[0, 0, 6], [0, 0, 2]]);
    // Any of its letters is its word, also the ones at its two ends.
    for (const x of [85, 97, 107]) expect(wordUnder(pages, 0, x, mid(0))).toMatchObject({ from: { offset: 2 }, to: { offset: 6 } });
    // Up and down: the place nearest to the column, though x falls there.
    const two = document([{ paragraph: 0, lines: [{ text: "abcdefgh " }, { ...line, start: 9, places: line.places!.map(([o, x]) => [o + 9, x]) }] }]);
    expect(short(stepLine(two, at(two, 0, 0, 0, 3), FWD, 91))).toEqual([0, 0, 14]);
  });
});

it("a page that is not loaded is asked for, never passed over", () => {
  const pages = document(DOC[0], null);
  const wrapped = at(pages, 0, 2, 0, 4);
  const ask = { ask: "page", page: 1 };
  expect([stepChar(pages, wrapped, FWD), stepWord(pages, wrapped, FWD), stepLine(pages, wrapped, FWD, LEFT)]).toEqual([ask, ask, ask]);
  // What needs no other page is answered.
  expect([short(stepChar(pages, wrapped, BACK)), short(lineEdge(pages, wrapped, FWD)), short(stepLine(pages, wrapped, BACK, 0))]).toEqual([[0, 2, 3], [0, 2, 5], [0, 1, 0]]);
  expect(stepChar(document(null, DOC[1]), { ...wrapped }, FWD)).toEqual({ ask: "page", page: 0 });
  // A place that is on no line: only the layout can tell.
  expect(stepChar(pages, { ...wrapped, line: 9 }, FWD)).toEqual({ ask: "step" });
});

describe("a step by line", () => {
  it("keeps the column over a short line and a page's end, and goes to the line's ends at the text's", () => {
    const lines = ["abcdefghij", "abc", "abcdefghij"];
    const pieces = lines.map((text, n): PieceSpec => ({ paragraph: n, rect: rect(LEFT, TOP + LINE * n, 468, LINE), lines: [{ text, up: n ? [[0, n - 1, 0]] : null, down: [n < 2 ? [0, n + 1, 0] : [1, 0, 0]] }] }));
    const pages = document(pieces, [{ paragraph: 3, lines: [{ text: "klmnopqrst", up: [[0, 2, 0]] }] }]);
    const x = LEFT + 8 * CHAR;
    const seen: unknown[] = [];
    let p = at(pages, 0, 0, 0, 8);
    for (const dir of [FWD, FWD, FWD, BACK]) seen.push(short((p = place(stepLine(pages, p, dir, x)))));
    expect(seen).toEqual([[0, 1, 3], [0, 2, 8], [1, 3, 8], [0, 2, 8]]);
    expect([short(stepLine(pages, at(pages, 0, 0, 0, 4), BACK, x)), short(stepLine(pages, at(pages, 1, 0, 0, 4), FWD, x))]).toEqual([[0, 0, 0], [1, 3, 10]]);
  });

  it("goes to the cell of the row that the layout named for the column", () => {
    const cell = (n: number, x: number): PieceSpec => ({ paragraph: n, rect: rect(x, 90, 150, 18), cell: rect(x - 5, 89, 156, 20), lines: [{ text: "ô ở đây" }] });
    const down: LineSpec["down"] = [[0, 1, 0], [228, [0, 2, 0]], [384.1, [0, 3, 0]]];
    const pages = document([{ paragraph: 0, lines: [{ text: "Bảng", down }] }, cell(1, 77), cell(2, 233), cell(3, 389)]);
    const to = (x: number) => place(stepLine(pages, at(pages, 0, 0, 0, 0), FWD, x)).piece;
    // The limit is a 32-bit number, and so is what it is compared with.
    expect([0, 80, 227.9, 228, 250, 384, 384.1, 900].map(to)).toEqual([1, 1, 1, 2, 2, 2, 3, 3]);
  });

  it("asks in the text that is not edited, and in text whose places are unknown", () => {
    const pages = document([
      { paragraph: 0, lines: [{ text: "một" }] },
      { paragraph: 100, kind: 1, lines: [{ text: "Hhead", down: [[0, 2, 0]] }] },
      { paragraph: 200, kind: 2, lines: [{ text: "xxxx", places: [[0, 72], [4, 96]], unknown: [0], up: [[0, 1, 0]] }] },
    ]);
    const [body, head] = [at(pages, 0, 0, 0, 0), at(pages, 0, 1, 0, 0)];
    expect([stepLine(pages, body, FWD, 72, true), stepLine(pages, head, FWD, 72), stepLine(pages, head, FWD, 80, true)]).toEqual(Array(3).fill({ ask: "step" }));
    expect(short(stepLine(pages, head, FWD, 200, true))).toEqual([0, 200, 4]);
  });
});

it("the ends of a line stay on it", () => {
  const pages = document(...DOC);
  const end = place(lineEdge(pages, at(pages, 0, 0, 0, 2), FWD));
  expect([end.line, end.offset, end.side]).toEqual([0, 8, "before"]);
  expect(short(lineEdge(pages, end, BACK))).toEqual([0, 0, 0]);
  expect(short(lineEdge(pages, at(pages, 0, 0, 1, 0), FWD))).toEqual([0, 0, 10]);
});

describe("words", () => {
  /** "Doanh thu, " / "đi", with a word that wraps in the middle: "dài" / "dòng". */
  const pages = document([
    { paragraph: 0, lines: [{ text: "Doanh thu, ", marks: [[0, 6], [5, 13], [6, 6], [9, 5], [10, 4]], ending: "wrap" }, { text: "đi dài", marks: [[0, 6], [2, 13], [3, 6]], ending: "wrap" }, { text: "dòng", marks: [[4, 5]], next: [0, 1, 0] }] },
    { paragraph: 1, rect: rect(LEFT, TOP + 3 * LINE, 468, LINE), lines: [{ text: "", previous: [0, 0, 2] }] },
  ]);
  const step = (line: number, index: number, dir: Dir) => short(stepWord(pages, at(pages, 0, 0, line, index), dir));

  it("steps go from mark to mark over the ends of lines, and to the end of the text", () => {
    expect([step(0, 0, FWD), step(0, 5, FWD), step(0, 9, FWD), step(1, 2, FWD), step(2, 4, FWD)]).toEqual([[0, 0, 5], [0, 0, 9], [0, 0, 13], [0, 0, 21], [0, 1, 0]]);
    expect([step(2, 4, BACK), step(1, 3, BACK), step(1, 0, BACK), step(0, 3, BACK), step(0, 0, BACK)]).toEqual([[0, 0, 14], [0, 0, 11], [0, 0, 6], [0, 0, 0], [0, 0, 0]]);
  });

  it("a double click takes the word with its space, over the end of a line", () => {
    const under = (line: number, index: number) => {
      const w = wordUnder(pages, 0, LEFT + CHAR * index + 1, mid(line));
      return w && !isAsk(w) ? [w.from.offset, w.to.offset] : w;
    };
    expect([under(0, 2), under(0, 5), under(0, 7), under(0, 9), under(0, 10)]).toEqual([[0, 6], [5, 6], [6, 9], [9, 10], [10, 11]]);
    expect([under(1, 0), under(1, 4), under(2, 1), under(2, 60), under(3, 0)]).toEqual([[11, 14], [14, 21], [14, 21], [14, 21], [0, 0]]);
    // Beside the text it is the first or the last letter's.
    expect(wordUnder(pages, 0, 10, mid(0))).toMatchObject({ from: { offset: 0 }, to: { offset: 6 } });
    // A run that ends with its line ends on that line.
    expect(wordUnder(pages, 0, LEFT + 10 * CHAR + 1, mid(0))).toMatchObject({ to: { line: 0, side: "before" } });
  });

  it("a word that goes on on a page that is not loaded, or into unknown text, is asked for", () => {
    const cut = document([{ paragraph: 0, lines: [{ text: "dài", ending: "wrap", next: [1, 0, 0], joinsNext: true, marks: [[0, 6]] }] }], null);
    expect(wordUnder(cut, 0, LEFT + 1, mid(0))).toEqual({ ask: "page", page: 1 });
    const unknown = document([{ paragraph: 0, lines: [{ text: "abxxxxcd", places: [[0, 72], [1, 78], [2, 84], [6, 108], [7, 114], [8, 120]], unknown: [2], marks: [[0, 6], [5, 5]] }] }]);
    expect([73, 90, 119].map((x) => wordUnder(unknown, 0, x, mid(0)))).toEqual(Array(3).fill({ ask: "step" }));
  });
});

describe("the keys by word follow the marks", () => {
  it("and stop at an empty paragraph and at a picture alone in one", () => {
    const word: [number, number][] = [[0, 6], [2, 5]];
    const line = (k: number) => rect(LEFT, TOP + k * LINE, 468, LINE);
    const pages = document([
      { paragraph: 0, rect: line(0), lines: [{ text: "ab", marks: word, next: [0, 1, 0] }] },
      { paragraph: 1, rect: line(1), lines: [{ text: "", marks: [[0, 7]], previous: [0, 0, 0], next: [0, 2, 0] }] },
      { paragraph: 2, rect: line(2), lines: [{ text: "\uFFFC", marks: [[0, 7]], previous: [0, 1, 0], next: [0, 3, 0] }] },
      { paragraph: 3, rect: line(3), lines: [{ text: "cd", marks: word, previous: [0, 2, 0] }] },
    ]);
    const stops = (from: TextPlace, dir: Dir, n: number) => Array.from({ length: n }, () => ((from = place(stepWord(pages, from, dir))), [from.paragraph, from.offset]));
    expect(stops(at(pages, 0, 0, 0, 0), FWD, 4)).toEqual([[0, 2], [1, 0], [2, 0], [3, 2]]);
    expect(stops(at(pages, 0, 3, 0, 2), BACK, 4)).toEqual([[3, 0], [2, 0], [1, 0], [0, 0]]);
  });
});
