/**
 * The text lines of a laid-out page with the links between them, and the lookups on them: the place
 * under a point, the caret's bar, the boxes of a selection. Lines, places and links come from the
 * layout. What they do not tell is not worked out here: the answer is then an {@link Ask}, and the
 * caller loads the page it names or puts the question to the layout.
 *
 * Lengths are page points. Offsets count the characters (Unicode scalar values) of a paragraph.
 */
import type { LineStyle, Rect, LaidTextLine as TextLine, TextPiece } from "amba-office-render";

/** A line of the same layout, and the least x at which a step up or down goes there. */
export interface Target {
  page: number;
  piece: number;
  line: number;
  from: number;
}

/** What the layout wrote onto a line. */
export interface LineLinks {
  up: Target[];
  down: Target[];
  previous: Target | null;
  next: Target | null;
  /** The line wraps, and its end and the start of the next one are one offset. */
  joinsPrevious: boolean;
  joinsNext: boolean;
  /** Copied text has a line break after this line. */
  breaks: boolean;
  /** {@link MARK} bits of each place. */
  marks: Uint8Array;
  /** Only on a line with text from right to left, where x falls while the offset grows. */
  leftToRight: LeftToRight | null;
}

/** A line as it is seen: its edges from left to right, and the letters between them. */
export interface LeftToRight {
  /** The index of the place at each edge. */
  edges: Uint32Array;
  /** One less: the index of the place before the letter between an edge and the next one. */
  letters: Uint32Array;
}

export const MARK = { wordRight: 1, wordLeft: 2, edge: 4, space: 8, unknown: 16 } as const;

/** Its lines have every place, also those inside text from right to left. */
export interface LinkedPiece extends TextPiece {
  /** In a header or footer. */
  band: boolean;
  /** Equal for the pieces of one text: the document's, one header or box, all footnotes, all endnotes. */
  story: string;
  /** Of a text that each page draws whole: a header, a footer, a text box. */
  wholeOnPage: boolean;
  /** Of a header row that is drawn again. */
  repeated: boolean;
  links: LineLinks[];
}

export interface LinkedPage {
  generation: number;
  fileVersion: string;
  page: number;
  /** The looks its lines name. */
  styles: LineStyle[];
  pieces: LinkedPiece[];
}

/** The loaded pages of one layout. One whose links are no longer current is not loaded. */
export type LinkedPages = (page: number) => LinkedPage | null | undefined;

interface LineRef {
  page: number;
  piece: number;
  line: number;
}

/** A place a caret can take, as the layout names it too. */
export interface TextPlace extends LineRef {
  index: number;
  paragraph: number;
  offset: number;
  /** The offset its line starts at: lines come in the order of the text by it, not by where they lie. */
  start: number;
  /** One offset can be the end of a line and the start of the next: `before` is the end. */
  side: "before" | "after";
}

/** `page`: load that page. Otherwise the question to put to the layout. */
export type Ask = { ask: "page"; page: number } | { ask: "hit" } | { ask: "step" };
export type Answer<T> = T | Ask;
export const isAsk = (a: object | null): a is Ask => !!a && "ask" in a;

/** A line that is loaded. */
export interface Spot {
  at: LineRef;
  piece: LinkedPiece;
  line: TextLine;
  links: LineLinks;
  /** The index of its last place. */
  last: number;
}

const spot = (piece: LinkedPiece, at: LineRef): Spot => {
  const line = piece.lines[at.line];
  return { at, piece, line, links: piece.links[at.line], last: line.offsets.length - 1 };
};

export function spotOf(pages: LinkedPages, { page, piece, line }: LineRef): Answer<Spot> {
  const p = pages(page);
  if (!p) return { ask: "page", page };
  return p.pieces[piece]?.lines[line] ? spot(p.pieces[piece], { page, piece, line }) : { ask: "step" };
}

export function placeOn({ at, piece, line, last }: Spot, index: number): TextPlace {
  const goesOn = line.ending === "wrap" || line.ending === "pageBreak";
  return { ...at, index, paragraph: piece.paragraph, offset: line.offsets[index], start: line.start, side: goesOn && index === last ? "before" : "after" };
}

/** Which of `n` ascending values is the last one not above `v`; -1 when all are. */
export function lastUpTo(n: number, value: (i: number) => number, v: number): number {
  let [lo, hi] = [0, n];
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (value(mid) <= v) lo = mid + 1;
    else hi = mid;
  }
  return lo - 1;
}

/** The edge of a line, counted from the left, that is the last one not right of `x`; -1 left of its text. */
const edgeUnder = ({ line: { xs }, links: { leftToRight } }: Spot, x: number) => lastUpTo(xs.length, (k) => xs[leftToRight ? leftToRight.edges[k] : k], x);

/** The place before the letter under `x`; beside the text it is the first or the last letter's. */
export function letterUnder(s: Spot, x: number): number {
  const k = edgeUnder(s, x);
  return k < 0 || k >= s.last ? Math.max(0, k < 0 ? 0 : s.last - 1) : (s.links.leftToRight?.letters[k] ?? k);
}

/** The index of the place of a line nearest to `x`; null inside text whose places are not known. */
export function nearest(s: Spot, x: number): number | null {
  const place = (k: number) => s.links.leftToRight?.edges[k] ?? k;
  const k = edgeUnder(s, x);
  if (k < 0 || k >= s.last) return place(Math.max(k, 0));
  if (s.links.marks[letterUnder(s, x)] & MARK.unknown) return null;
  return place(x < (s.line.xs[place(k)] + s.line.xs[place(k + 1)]) / 2 ? k : k + 1);
}

const common = (a: Rect, b: Rect): Rect => {
  const [x, y] = [Math.max(a.x, b.x), Math.max(a.y, b.y)];
  return { x, y, w: Math.min(a.x + a.w, b.x + b.w) - x, h: Math.min(bottom(a), bottom(b)) - y };
};
const bottom = (r: Rect) => r.y + r.h;
const beyond = (v: number, from: number, to: number) => Math.max(from - v, v - to, 0);
const equal = (a: Rect | null, b: Rect | null) => !!a && !!b && a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h;

/** Those in the smallest box that holds the point; null when none does. */
function inside(spots: Spot[], box: "clip" | "cell", x: number, y: number): Spot[] | null {
  let own: Rect | null = null;
  for (const { piece } of spots) {
    const b = piece[box];
    if (b && !beyond(x, b.x, b.x + b.w) && !beyond(y, b.y, bottom(b)) && (!own || b.w * b.h < own.w * own.h)) own = b;
  }
  return own && spots.filter((s) => equal(s.piece[box], own));
}

/** The line a point of a page means; null on a page without such text. `band`: headers and footers are edited, and nothing else is meant. */
export function lineUnder(pages: LinkedPages, page: number, x: number, y: number, band = false): Answer<Spot> | null {
  const p = pages(page);
  if (!p) return { ask: "page", page };
  const all = p.pieces.flatMap((piece, n) => (piece.band === band ? piece.lines.map((_, line) => spot(piece, { page, piece: n, line })) : []));
  // A line that its text box cuts off is not there.
  const seen = all.filter(({ piece: { clip }, line }) => !clip || (line.bottom > clip.y && line.top < bottom(clip)));
  const free = seen.filter((s) => !s.piece.clip);
  const lines = inside(seen, "clip", x, y) ?? (free.length ? free : seen);
  let best: Spot | null = null;
  let least = Infinity;
  for (const s of inside(lines, "cell", x, y) ?? lines) {
    const { rect } = s.piece;
    const far = beyond(y, s.line.top, s.line.bottom) + beyond(x, rect.x, rect.x + rect.w);
    if (far < least || (far === least && best && rect.w < best.piece.rect.w)) [best, least] = [s, far];
  }
  return best;
}

/** The place a click means; null on a page without such text. */
export function hit(pages: LinkedPages, page: number, x: number, y: number, band = false): Answer<TextPlace> | null {
  const s = lineUnder(pages, page, x, y, band);
  if (!s || isAsk(s)) return s;
  const i = nearest(s, x);
  return i === null ? { ask: "hit" } : placeOn(s, i);
}

/** The caret's bar at a place. */
export function caretBar(pages: LinkedPages, p: TextPlace): Answer<Rect> {
  const s = spotOf(pages, p);
  return isAsk(s) ? s : { x: s.line.xs[p.index], y: s.line.baseline - s.line.ascent, w: 0, h: s.line.ascent + s.line.descent };
}

export const sameLine = (a: LineRef, b: LineRef) => a.page === b.page && a.piece === b.piece && a.line === b.line;
/**
 * Counts the lines a walk along the links goes to; true once they are more than the pages it was on
 * have: the links lead round in a ring, which the layout never writes but the bytes can hold.
 */
export function ringCheck(): (s: Spot, pages: LinkedPages) => boolean {
  const been = new Set<number>();
  let left = 0;
  return ({ at }, pages) => {
    if (!been.has(at.page)) {
      been.add(at.page);
      for (const p of pages(at.page)?.pieces ?? []) left += p.lines.length;
    }
    return left-- <= 0;
  };
}

/** A line and that of a place in the order of the text; negative: it comes first. The place's own page need not be loaded. */
export const order = (l: LineRef, paragraph: number, start: number, p: TextPlace) =>
  sameLine(l, p) ? 0 : paragraph - p.paragraph || start - p.start || l.page - p.page || l.piece - p.piece || l.line - p.line;

/** Two places of one text in the order of the text; negative: `a` comes first. */
export const compare = (a: TextPlace, b: TextPlace) => order(a, a.paragraph, a.start, b) || a.index - b.index;
export const inOrder = (a: TextPlace, b: TextPlace): [TextPlace, TextPlace] => (compare(a, b) > 0 ? [b, a] : [a, b]);

/** Left and right of the letters from place `i` to place `k`, one for each part that stands together. */
function spans({ line: { xs }, links: { leftToRight } }: Spot, i: number, k: number): [left: number, right: number][] {
  if (k <= i) return [];
  if (!leftToRight) return [[xs[i], xs[k]]];
  const { edges, letters } = leftToRight;
  const out: [number, number][] = [];
  letters.forEach((letter, n) => {
    if (letter < i || letter >= k) return;
    if (n && letters[n - 1] >= i && letters[n - 1] < k) out[out.length - 1][1] = xs[edges[n + 1]];
    else out.push([xs[edges[n]], xs[edges[n + 1]]]);
  });
  return out;
}

/** The boxes of a selection in the text `story` on a page, line by line; the pages between need not be loaded. */
export function selectionRects(pages: LinkedPages, story: string, a: TextPlace, b: TextPlace, page: number): Answer<Rect[]> {
  const p = pages(page);
  if (!p) return { ask: "page", page };
  const [from, to] = inOrder(a, b);
  return p.pieces.flatMap((piece, n) => {
    if (piece.story !== story) return [];
    return piece.lines.flatMap((l, line): Rect[] => {
      const s = spot(piece, { page, piece: n, line });
      const [first, last] = [sameLine(s.at, from), sameLine(s.at, to)];
      if ((!first && !last && piece.repeated) || order(s.at, piece.paragraph, l.start, from) < 0 || order(s.at, piece.paragraph, l.start, to) > 0) return [];
      const boxes = spans(s, first ? from.index : 0, last ? to.index : s.last).map(([x, right]) => ({ x, y: l.baseline - l.ascent, w: right - x, h: l.ascent + l.descent }));
      const { clip } = piece;
      return clip ? boxes.map((r) => common(r, clip)).filter((r) => r.w > 0 && r.h > 0) : boxes;
    });
  });
}
