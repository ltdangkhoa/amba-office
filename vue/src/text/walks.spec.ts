// Links that lead round in a ring. The layout never writes them, but the reader takes any bytes: a lookup has to
// come to an end, whether the reader refuses the page or the walk stops.
import { describe, expect, it } from "vitest";
import { textBetween } from "./find";
import { stepChar, stepWord, wordUnder } from "./follow";
import { placeOn, spotOf, type LinkedPages, type Spot, type TextPlace } from "./lines";
import { decodeLinkedPage } from "./links";
import { LEFT, mid, pageBytes, type PieceSpec } from "./lines.testkit";
import { placeOf } from "./place";

const LOOKS = 5000;
/** Runs `ask` on the pages `specs`: true when it comes to an end within a number of looks at a page, or the reader refuses them. */
function ends(specs: PieceSpec[][], ask: (pages: LinkedPages, at: (page: number, line: number, index: number) => TextPlace) => unknown): boolean {
  let pages: LinkedPages;
  try {
    const held = specs.map((p, page) => decodeLinkedPage(pageBytes({ page }, p)).linked);
    pages = (n) => held[n];
  } catch {
    return true;
  }
  let looks = 0;
  const counted: LinkedPages = (n) => {
    if (++looks > LOOKS) throw new Error("walks on");
    return pages(n);
  };
  try {
    ask(counted, (page, line, index) => placeOn(spotOf(pages, { page, piece: 0, line }) as Spot, index));
    return true;
  } catch (e) {
    if (/walks on|call stack/.test(String(e))) return false;
    throw e;
  }
}

describe("a ring of links has an end", () => {
  /** Two lines, the second of which leads back to the first, with no mark on them. */
  const ring: PieceSpec[] = [{ paragraph: 0, lines: [{ text: "ab", previous: [0, 0, 1], joinsPrevious: true }, { text: "cd", ending: "wrap", next: [0, 0, 0], joinsNext: true }] }];
  /** Lines of one place each, joined. */
  const empty: PieceSpec[] = [{ paragraph: 0, lines: [{ text: "", previous: [0, 0, 1], joinsPrevious: true }, { text: "", ending: "wrap", next: [0, 0, 0], joinsNext: true }] }];
  /** The same over two pages: the reader of one page cannot see it. */
  const over: PieceSpec[][] = [0, 1].map((page) => [{ paragraph: 0, lines: [{ text: "ab", start: page * 2, ending: "wrap", previous: [1 - page, 0, 0], next: [1 - page, 0, 0], joinsPrevious: true, joinsNext: true }] }]);

  it.each(["back", "forward"] as const)("left and right, %s", (dir) => {
    expect(ends([empty], (p, at) => stepChar(p, at(0, 0, 0), dir))).toBe(true);
  });
  it.each(["back", "forward"] as const)("by word, %s", (dir) => {
    expect(ends([ring], (p, at) => stepWord(p, at(0, 0, 1), dir))).toBe(true);
    expect(ends(over, (p, at) => stepWord(p, at(0, 0, 1), dir))).toBe(true);
  });
  it("a double click", () => {
    expect(ends([ring], (p) => wordUnder(p, 0, LEFT + 7, mid(0)))).toBe(true);
    expect(ends(over, (p) => wordUnder(p, 0, LEFT + 7, mid(0)))).toBe(true);
  });
  it("copied text whose end is not on the way", () => {
    const texts = () => ["abcd", "x"];
    const beside: PieceSpec[] = [...ring, { paragraph: 1, lines: [{ text: "x", previous: null }] }];
    expect(ends([beside], (p, at) => textBetween(p, texts, at(0, 0, 0), { ...at(0, 0, 0), piece: 1, paragraph: 1 }))).toBe(true);
  });
  it("the place of an offset", () => {
    const zero: PieceSpec[] = [{ paragraph: 0, lines: [{ text: "", start: 1, previous: [0, 0, 1], joinsPrevious: true }, { text: "", start: 1, ending: "wrap", next: [0, 0, 0], joinsNext: true }] }];
    expect(ends([zero], (p) => placeOf(p, 1, { paragraph: 0, offset: 1, side: "before", page: 0 }))).toBe(true);
  });
  it("text without a mark, and no ring, is still walked to its end", () => {
    const long: PieceSpec[] = [{ paragraph: 0, lines: Array.from({ length: 300 }, () => ({ text: "ab" })) }];
    expect(ends([long], (p, at) => expect(stepWord(p, at(0, 0, 0), "forward")).toMatchObject({ line: 299, index: 2 }))).toBe(true);
  });
});
