/**
 * The text of a Word page as the page view reads it: lines with a box per character, for selection,
 * copy, find and exact highlights. It is taken from the lines Rust sent (`linedText`), and places are
 * looked up there. A page as the user sees it while a paragraph is typed in (`typedPage`) has lines of
 * its own, and a point on it is told from their boxes. Positions are page points (y down).
 */
import { firstMarked, MARKS_MAX } from "../text/find";
import { findAllText, normalizeText, type FindOptions } from "../text/quote";
import type { DocxFragmentInfo, DocxPtRect } from "./types";
import { caretOfPlace, placeOfCaret, type LineAt } from "./linedText";
import { classOf as charClass, isAsk, letterUnder, lineUnder, nearest, placeOn, selectionRects, type CharClass, type LinkedPage, type TextPlace } from "./textLines";

/** The character an inline picture is in its paragraph's text: carets
 * and offsets count it, copied and searched text leaves it out. */
export const OBJECT_CHAR = "\uFFFC";
/** What stands for a note's number (U+FFF9) and for a picture in a paragraph's text: no part of what is copied. */
export const withoutObjects = (text: string) => text.replace(/[\ufff9\ufffc]/g, "");

export interface TextChar {
  ch: string;
  x0: number;
  x1: number;
  /** CSS font and RGBA colour of the run it was drawn in (typed text drawn alike). */
  font?: string;
  color?: number;
  /** Drawn as a capital; `ch` is the letter of the file. */
  caps?: boolean;
}

export interface TextLine {
  baseline: number;
  top: number;
  bottom: number;
  chars: TextChar[];
  text: string;
  /** CSS font and RGBA colour of the line's tallest run (redraws typed text). */
  font?: string;
  color?: number;
  /** Left and right of the paragraph box the line is in (its hit region), page points. */
  box?: { x0: number; x1: number };
  /** Its list label, where that is none of `chars`. */
  label?: { text: string; x0: number; x1: number };
  /** Where it stands in the lines Rust sent. */
  laid?: LineAt;
  /** Text typed into it is drawn in capitals (an empty line has no letter that tells it). */
  caps?: boolean;
}

export interface PageText {
  lines: TextLine[];
  /** The lines Rust sent it is taken from: places are looked up there. `first`: the first line of each piece. */
  lined?: { page: LinkedPage; band: boolean; first: number[] };
}

/** A place between two characters: before `chars[index]` of `lines[line]`. */
export interface Caret {
  line: number;
  index: number;
}

/** Width of `text` drawn in the CSS font `font`, CSS px at one px per point. `kerned`: whether such text in that font
 * is laid out with pair kerning, and so measured and drawn with it; without it none is. */
export type Measure = ((text: string, font: string) => number) & { kerned?: (font: string, text: string) => boolean };

/** What the lines Rust sent say of a point: the caret there, `line`: the line and the place before the letter there.
 * `asks`: the text there has places nobody knows, and the caret is only the last known one before them. */
export function pointOn(pt: PageText, x: number, y: number, ok?: (line: number) => boolean): { c: Caret; asks: boolean; band: boolean; letter: TextPlace } | null {
  const { page, first } = pt.lined!;
  let { band } = pt.lined!;
  let of: LinkedPage = page;
  if (ok) {
    const pieces = page.pieces.map((p, n) => (p.lines.length && pt.lines[first[n]]?.laid?.piece === n && ok(first[n]) ? p : { ...p, lines: [], links: [] }));
    of = { ...page, pieces };
    band = !!pieces.find((q) => q.lines.length)?.band;
  } else if (band) {
    // In header mode a click on the text of the page means that text, and nothing is written there.
    const under = lineUnder(() => page, page.page, x, y);
    if (under && !isAsk(under) && y >= under.line.top && y <= under.line.bottom) band = false;
  }
  const s = lineUnder(() => of, page.page, x, y, band);
  if (!s || isAsk(s)) return null;
  const letter = placeOn(s, letterUnder(s, x));
  const i = nearest(s, x);
  return { c: caretOfPlace(pt, i === null ? letter : placeOn(s, i)), asks: i === null, band, letter };
}

/** The caret nearest to a point of the page; `ok`: on one of these lines, all of a text. */
export function caretAt(pt: PageText, x: number, y: number, ok?: (line: number) => boolean): Caret | null {
  if (!pt.lines.length) return null;
  if (pt.lined) return pointOn(pt, x, y, ok)?.c ?? null;
  let best = -1;
  let bestDist = Infinity;
  let bestWidth = Infinity;
  pt.lines.forEach((l, i) => {
    if (ok && !ok(i)) return;
    // Distance to the line's band; beside it, to its paragraph box (cells, columns).
    const dy = y < l.top ? l.top - y : y > l.bottom ? y - l.bottom : 0;
    const dx = !l.box ? 0 : x < l.box.x0 ? l.box.x0 - x : x > l.box.x1 ? x - l.box.x1 : 0;
    const d = dy + dx;
    // A tie goes to the narrower box: a text box inside a paragraph's column wins over the paragraph.
    const w = l.box ? l.box.x1 - l.box.x0 : Infinity;
    if (d < bestDist || (d === bestDist && w < bestWidth)) {
      bestDist = d;
      bestWidth = w;
      best = i;
    }
  });
  if (best < 0) return null;
  const chars = pt.lines[best].chars;
  let index = chars.length;
  for (let i = 0; i < chars.length; i++) {
    if (x < (chars[i].x0 + chars[i].x1) / 2) {
      index = i;
      break;
    }
  }
  return { line: best, index };
}

export const classOf = (chars: TextChar[], i: number): CharClass => charClass((k) => chars[k]?.ch, i);

/** The character under a page point (null without text): its line and index. */
export function charAt(pt: PageText, x: number, y: number): Caret | null {
  const c = caretAt(pt, x, y);
  if (!c) return null;
  const chars = pt.lines[c.line].chars;
  if (!chars.length) return null;
  const i = chars.findIndex((ch) => x < ch.x1);
  return { line: c.line, index: i < 0 ? chars.length - 1 : i };
}

/** The word around character `c` (a double click, as in Word): a run of word characters, of
 * spaces, or one other character. Returns the carets before and after it. */
export function wordAt(pt: PageText, c: Caret): [Caret, Caret] {
  const chars = pt.lines[c.line]?.chars ?? [];
  const k = classOf(chars, c.index);
  let a = c.index;
  let b = c.index + 1;
  if (k !== "other") {
    while (a > 0 && classOf(chars, a - 1) === k) a--;
    while (b < chars.length && classOf(chars, b) === k) b++;
  }
  return [{ line: c.line, index: a }, { line: c.line, index: b }];
}

/** [`wordAt`] as a double click selects it in Word: a word also takes the space after it, so
 * typing over it leaves no double space; not at the end of its paragraph, nor before punctuation. */
export function wordWithSpace(pt: PageText, c: Caret, fragments: DocxFragmentInfo[]): [Caret, Caret] {
  const [a, b] = wordAt(pt, c);
  const line = pt.lines[c.line];
  if (!line || classOf(line.chars, c.index) !== "word" || classOf(line.chars, b.index) !== "space" || line.chars[b.index].ch === "\n") return [a, b];
  const after = line.chars[b.index + 1] ?? nextLineStart(pt, c.line, fragments);
  if (!after || /^\p{P}$/u.test(after.ch)) return [a, b];
  return [a, { line: c.line, index: b.index + 1 }];
}

/** The first character of the line below when it belongs to the same paragraph. */
function nextLineStart(pt: PageText, li: number, fragments: DocxFragmentInfo[]): TextChar | null {
  const next = pt.lines[li + 1];
  if (!next?.chars.length) return null;
  return lineParagraph(next, fragments) === lineParagraph(pt.lines[li], fragments) ? next.chars[0] : null;
}

/** The paragraph around character `c` on this page (a triple click): its lines, or the one
 * line when it lies outside every paragraph fragment. */
export function paragraphAt(pt: PageText, c: Caret, fragments: DocxFragmentInfo[]): [Caret, Caret] {
  const line = pt.lines[c.line];
  const para = line ? lineParagraph(line, fragments) : null;
  let first = c.line;
  let last = c.line;
  if (para !== null) {
    while (first > 0 && lineParagraph(pt.lines[first - 1], fragments) === para) first--;
    while (last < pt.lines.length - 1 && lineParagraph(pt.lines[last + 1], fragments) === para) last++;
  }
  return [{ line: first, index: 0 }, { line: last, index: pt.lines[last]?.chars.length ?? 0 }];
}

export function compareCarets(a: Caret, b: Caret): number {
  return a.line - b.line || a.index - b.index;
}

/** The boxes covering characters `[from, to)` (carets, ordered or not), one per line. */
export function rangeRects(pt: PageText, a: Caret, b: Caret): DocxPtRect[] {
  const [s, e] = compareCarets(a, b) <= 0 ? [a, b] : [b, a];
  if (pt.lined) return linedRects(pt, s, e);
  const out: DocxPtRect[] = [];
  for (let li = s.line; li <= e.line; li++) {
    const l = pt.lines[li];
    if (!l) continue;
    const from = li === s.line ? s.index : 0;
    const to = li === e.line ? e.index : l.chars.length;
    if (to <= from) continue;
    const x0 = l.chars[from].x0;
    const x1 = l.chars[to - 1].x1;
    out.push({ x: x0, y: l.top, w: Math.max(0, x1 - x0), h: l.bottom - l.top });
  }
  return out;
}

/** The part of a selection from `a` to `b` that is in the text `a` stands in: one never goes on in another. */
export function inStory(pt: PageText, a: Caret, b: Caret): Caret {
  const storyOf = (line: number) => pt.lined?.page.pieces[pt.lines[line]?.laid?.piece ?? -1]?.story;
  const story = storyOf(a.line);
  let line = b.line;
  while (line > a.line && storyOf(line) !== story) line--;
  return line === b.line ? b : { line, index: pt.lines[line].chars.length };
}

function linedRects(pt: PageText, a: Caret, b: Caret): DocxPtRect[] {
  const { page } = pt.lined!;
  const [from, to] = [a, inStory(pt, a, b)].map((c) => placeOfCaret(() => pt, page.page, c));
  if (!from || !to) return [];
  const rects = selectionRects((n) => (n === page.page ? page : null), page.pieces[from.piece].story, from, to, page.page);
  return isAsk(rects) ? [] : rects.filter((r) => r.w > 0);
}

/** The paragraph a line belongs to, from the page's fragments (null outside them). */
export function lineParagraph(line: TextLine, fragments: DocxFragmentInfo[]): number | null {
  return lineFragment(line, fragments)?.paragraph ?? null;
}

/** The fragment a line belongs to (a paragraph may have two on a page: two columns). */
export function lineFragment(line: TextLine, fragments: DocxFragmentInfo[]): DocxFragmentInfo | null {
  const own = line.laid?.frag;
  return (own && fragments.find((f) => f === own || (f.paragraph === own.paragraph && f.page === own.page && f.start === own.start && f.rect.x === own.rect.x))) ?? null;
}

/** The page's text with every UTF-16 unit mapped back to its line and character. */
function flatten(pt: PageText): { text: string; at: Array<Caret | null> } {
  let text = "";
  const at: Array<Caret | null> = [];
  pt.lines.forEach((l, li) => {
    if (li > 0) {
      text += " ";
      at.push(null);
    }
    l.chars.forEach((c, ci) => {
      // A picture reads as a space: the words on either side of it stay apart.
      text += c.ch === OBJECT_CHAR ? " " : c.ch;
      for (let k = 0; k < c.ch.length; k++) at.push({ line: li, index: ci });
    });
  });
  return { text, at };
}

/** A match on a page: its boxes and where it starts (for ordering). */
export interface PageMatch {
  rects: DocxPtRect[];
  start: Caret;
}

function matchOf(pt: PageText, at: Array<Caret | null>, from: number, to: number): PageMatch | null {
  let s: Caret | null = null;
  let e: Caret | null = null;
  for (let i = from; i < to; i++) {
    const c = at[i];
    if (!c) continue;
    s ??= c;
    e = c;
  }
  if (!s || !e) return null;
  return { rects: rangeRects(pt, s, { line: e.line, index: e.index + 1 }), start: s };
}

/** Every occurrence of `query` on the page (case and whitespace runs folded), in reading order. */
export function findOnPage(pt: PageText, query: string, opts: FindOptions = {}): PageMatch[] {
  return matchesAround(pt, query, opts, -1, Infinity).map(({ match }) => match);
}

/** The matches to mark on the page with their numbers in reading order: all of them or, where there are more than
 * `max`, those around number `current`. */
export function matchesAround(pt: PageText, query: string, opts: FindOptions, current: number, max = MARKS_MAX): Array<{ match: PageMatch; n: number }> {
  const flat = flatten(pt);
  const found = findAllText(flat.text, query, opts);
  const first = found.length > max ? firstMarked(found.length, current) : 0;
  const out: Array<{ match: PageMatch; n: number }> = [];
  for (const [from, to] of found.slice(first, first + max)) {
    const match = matchOf(pt, flat.at, from, to);
    if (match) out.push({ match, n: first + out.length });
  }
  return out;
}

/** The first match of a quote on the page, trying strict then looser folds. */
export function quoteOnPage(pt: PageText, quote: string): PageMatch | null {
  const flat = flatten(pt);
  for (const level of [0, 1, 2] as const) {
    const needle = normalizeText(quote, level).text;
    if (!needle) return null;
    const hay = normalizeText(flat.text, level);
    const i = hay.text.indexOf(needle);
    if (i >= 0) return matchOf(pt, flat.at, hay.map[i], (hay.map[i + needle.length - 1] ?? hay.map[i]) + 1);
  }
  return null;
}

/** A box laid over a painted page: a find hit, the current hit, the reference, the selection,
 * or one of the host's. */
export type PageMarkKind = "find" | "current" | "ref" | "sel" | "comment" | "commentActive";
export interface PageMark {
  rect: DocxPtRect;
  /** Its look: the class `word-page-mark--<kind>`, which a host gives for a kind of its own. */
  kind: PageMarkKind | (string & {});
  /** Text a host's mark shows over the place (`phase`: old, then new). It is drawn only, never written. */
  text?: string;
  phase?: "old" | "new";
}
