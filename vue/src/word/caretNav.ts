/**
 * Caret positions and moves in the Word page view. A caret is a place between two characters of a page:
 * page, line of that page's text and the index of the character it sits before. A step is looked up in
 * the lines Rust sent and asked of the layout where they do not tell it; none is worked out here.
 *
 * A page that is not read has no text; a caret moved onto it is kept as is ("pending", possibly `END`
 * for its last place) and clamped once the page's text exists.
 */
import type { WordStep } from "./port";
import type { DocxFragmentInfo } from "./types";
import { caretAt, type Caret, type PageText, type TextLine } from "./pageText";
import { answeredCaret, areaOf, caretOfPlace, linkedPages, placeOfCaret, placeRef } from "./linedText";
import type { LineAnswers } from "./lineAnswers";
import { caretToOffset } from "./paraOffset";
import { endOfStory } from "./storyLines";
import * as lookup from "./textLines";

export interface DocCaret extends Caret {
  page: number;
}

/** A line or index past the end: the last place of a page whose text is not known yet. */
export const END = Number.MAX_SAFE_INTEGER;

export interface CaretNav {
  textOf: (page: number) => PageText | null;
  pageCount: () => number;
  /** A step needs a page that is not read, or an answer that is on its way: the caret stays, and the step is to
   * be made again once it is there. */
  missing?: (what: number | "answer") => void;
  /** Asks the layout for a step its lines do not tell. */
  ask?: LineAnswers["step"];
}

/** Where the step leads by what the layout answers; `c` where there is nothing, or not yet. Null: it cannot be asked. */
export function askStep(c: DocCaret, nav: CaretNav, step: Omit<WordStep, "from" | "area">): DocCaret | null {
  const from = nav.ask && placeOfCaret(nav.textOf, c.page, c);
  if (!from) return null;
  const told = nav.ask!({ from: placeRef(from), ...step, area: areaOf(!!linkedPages(nav.textOf)(from.page)?.pieces[from.piece].band) });
  if (!told) return told === undefined && nav.missing?.("answer"), c;
  const to = answeredCaret(nav.textOf, told.to);
  if (to === undefined) nav.missing?.(told.to.page);
  return to ?? c;
}

type Step = (pages: lookup.LinkedPages, from: lookup.TextPlace) => lookup.Answer<lookup.TextPlace>;

/** A step on the lines Rust sent, `asked` where they do not tell it. Where neither can tell, the caret stays. */
function looked(c: DocCaret, nav: CaretNav, asked: Omit<WordStep, "from" | "area">, step: Step): DocCaret {
  if (!nav.textOf(c.page)?.lined) return nav.missing?.(c.page), c;
  const from = placeOfCaret(nav.textOf, c.page, c);
  if (!from) return c;
  const to = step(linkedPages(nav.textOf), from);
  if (!lookup.isAsk(to)) return { page: to.page, ...caretOfPlace(nav.textOf(to.page)!, to) };
  if (to.ask !== "page") return askStep(c, nav, asked) ?? c;
  nav.missing?.(to.page);
  return c;
}
export const way = (dir: 1 | -1): lookup.Dir => (dir > 0 ? "forward" : "back");

export function compareDocCarets(a: DocCaret, b: DocCaret): number {
  return a.page - b.page || a.line - b.line || a.index - b.index;
}

export function sameCaret(a: DocCaret | null | undefined, b: DocCaret | null | undefined): boolean {
  return !!a && !!b && compareDocCarets(a, b) === 0;
}

/** The caret limited to its page's text (unchanged while the page has none yet). */
export function clampCaret(c: DocCaret, nav: CaretNav): DocCaret {
  const pt = nav.textOf(c.page);
  if (!pt) return c;
  if (!pt.lines.length) return { page: c.page, line: 0, index: 0 };
  const line = Math.max(0, Math.min(c.line, pt.lines.length - 1));
  const index = Math.max(0, Math.min(c.index, pt.lines[line].chars.length));
  return line === c.line && index === c.index ? c : { page: c.page, line, index };
}

/** The x of a place of a line (its end past the last one). */
export function caretX(line: TextLine, index: number): number {
  const xs = line.laid?.xs;
  return xs ? xs[Math.max(0, Math.min(index, xs.length - 1))] : (line.chars[0]?.x0 ?? line.box?.x0 ?? 0);
}

/** The caret's bar on its page: x, top and height in page points (null without its text). */
export function caretBox(pt: PageText | null, c: Caret): { x: number; y: number; h: number } | null {
  const line = pt?.lines[c.line];
  return line ? { x: caretX(line, c.index), y: line.top, h: line.bottom - line.top } : null;
}

/** The caret nearest to a point of a page (null without text there); `ok`: on one of these lines. */
export function hitCaret(nav: CaretNav, page: number, x: number, y: number, ok?: (line: number) => boolean): DocCaret | null {
  const pt = nav.textOf(page);
  const c = pt ? caretAt(pt, x, y, ok) : null;
  return c ? { page, ...c } : null;
}

/** One character left or right. */
export function stepChar(c: DocCaret, dir: 1 | -1, nav: CaretNav): DocCaret {
  return looked(clampCaret(c, nav), nav, { by: "char", dir: way(dir) }, (pages, from) => lookup.stepChar(pages, from, way(dir)));
}

/** By word, as ⌥← / ⌥→ on a Mac: skip what is not a word, then to the word's far end. */
export function stepWord(c: DocCaret, dir: 1 | -1, nav: CaretNav): DocCaret {
  return looked(clampCaret(c, nav), nav, { by: "word", dir: way(dir) }, (pages, from) => lookup.stepWord(pages, from, way(dir)));
}

/** The start (−1) or end (1) of the caret's line. */
export function lineEdge(c0: DocCaret, dir: 1 | -1, nav: CaretNav): DocCaret {
  const c = clampCaret(c0, nav);
  const line = nav.textOf(c.page)?.lines[c.line];
  if (!line) return c;
  return { ...c, index: dir > 0 ? line.chars.length : 0 };
}

/** The document's first (−1) or last (1) place, for the caret `from`; with `story` that of this text, which it stands in. */
export function docEdge(dir: 1 | -1, nav: CaretNav, from?: DocCaret, story: string | null = null): DocCaret {
  const n = nav.pageCount();
  if (from && story !== null && n > 0) return endOfStory(nav.textOf, story, dir > 0 ? n - 1 : 0, from.page, dir, nav.missing) ?? from;
  const told = from && askStep(from, nav, { by: "documentEdge", dir: way(dir) });
  if (told) return told;
  const at: DocCaret = dir < 0 || n <= 0 ? { page: 0, line: 0, index: 0 } : { page: n - 1, line: END, index: END };
  if (nav.missing && n > 0 && !nav.textOf(at.page)?.lined) nav.missing(at.page);
  return clampCaret(at, nav);
}

/** One line up or down at `goalX` (page points; kept over the moves, as a sticky column). From the first line
 * up goes to its start, from the last line down to its end, as in Word. */
export function stepLine(c: DocCaret, dir: 1 | -1, goalX: number, nav: CaretNav): DocCaret {
  return looked(clampCaret(c, nav), nav, { by: "line", dir: way(dir), goalX }, (pages, from) => lookup.stepLine(pages, from, way(dir), goalX, !!pages(from.page)?.pieces[from.piece].band));
}

/** The caret as a paragraph of the layout and a code-point offset in its text, for editing; null outside `fragments`. */
export function caretParagraphOffset(pt: PageText | null, c: Caret, fragments: DocxFragmentInfo[]): { paragraph: number; offset: number } | null {
  return caretToOffset(pt, c, fragments);
}
