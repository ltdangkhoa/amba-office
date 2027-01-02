/**
 * Text of the slide view: paragraphs rebuilt from the laid-out lines Rust sends
 * (`pptx_slide_layout`), find across slides (case and whitespace folded, as quotes are), the
 * rectangles of a match from the layout's lines, the slide a reference points at (with
 * a quote on it or one of its shapes), and
 * a slide's plain text for copying.
 */
import { foldWithMap } from "../text/fold";
import type { DocumentTarget } from "../document/host";
import type { PptxSlideLayout, SlidePtRect, SlideTextInfo } from "./types";
import { findOnPage, type TextFound } from "../text/find";
import { isAsk, selectionRects, type LinkedPages, type TextPlace } from "../text/lines";
import { placeOf } from "../text/place";
import { findOnSlide, findShape, linedSlide, onlyPieces, rangeRects as selRects, readingOrder, type LinedSlide } from "./slideSelection";

/** One paragraph of a slide: its lines and its text (Unicode scalar values, as `start`). */
export interface SlideParagraph {
  slide: number;
  paragraph: number;
  shape: string;
  /** Index among the shape's own paragraphs (what the text edit addresses); null: not editable. */
  shapePara: number | null;
  /** Id of the shape whose text body holds the paragraph (a group's child, a table's frame;
   * else `shape`) and the table cell `[row, column]`. */
  editShape: string;
  cell: [number, number] | null;
  lines: SlideTextInfo[];
  /** The paragraph's characters; `chars.join("")` is its text. */
  chars: string[];
  /** Its lines as the layout laid them out, read when they are first asked for; null for turned text. */
  lined?: () => LinedParagraph | null;
  /** All lines of its slide, for a search through every paragraph; null without any. */
  linedSlide?: () => LinedSlide | null;
  /** The box of its table cell; null outside a table, and in one that is turned itself. */
  cellBox?: () => SlidePtRect | null;
}

/** A paragraph in the layout's lines. */
export interface LinedParagraph {
  /** Its slide as page 0 with the lines of this paragraph alone. */
  pages: LinkedPages;
  paragraph: number;
  piece: number;
}

/** A match: its slide and its rectangles in slide points. */
export interface SlideHit {
  slide: number;
  shape: string;
  rects: SlidePtRect[];
}

/** A line break inside a paragraph (the text edit's own character for `a:br`). */
export const LINE_BREAK = "\u000b";
const BREAKS = /\u000b/g;

function linedParagraph(layout: PptxSlideLayout, slide: number, paragraph: number): LinedParagraph | null {
  const all = linedSlide(layout, slide);
  const piece = all?.pieceOf.get(paragraph);
  if (!all || piece === undefined) return null;
  return { pages: onlyPieces(all, (i) => i === piece), paragraph, piece };
}

function cellBoxOf(layout: PptxSlideLayout, t: SlideTextInfo): SlidePtRect | null {
  const all = t.cell ? linedSlide(layout, t.slide) : null;
  const piece = all?.pieceOf.get(t.paragraph);
  return (all && piece !== undefined ? all.page.pieces[piece].cell : t.cellBox) ?? null;
}

const once = <T>(make: () => T): (() => T) => {
  let known: { value: T } | null = null;
  return () => (known ??= { value: make() }).value;
};

/** The place at an offset of a paragraph. An offset at a wrap has two: `before` is the end of the upper line. */
export function placeIn(l: LinedParagraph, offset: number, side: "before" | "after"): TextPlace | null {
  const p = placeOf(l.pages, 1, { paragraph: l.paragraph, offset, side, page: 0 });
  return p && !isAsk(p) ? p : null;
}

/** The paragraphs of the layout, in slide and drawing order. */
export function paragraphsOf(layout: PptxSlideLayout): SlideParagraph[] {
  const out: SlideParagraph[] = [];
  let cur: SlideParagraph | null = null;
  for (const t of layout.texts) {
    if (!cur || cur.slide !== t.slide || cur.paragraph !== t.paragraph) {
      cur = { slide: t.slide, paragraph: t.paragraph, shape: t.shape, shapePara: t.shapePara ?? null, editShape: t.editShape ?? t.shape, cell: t.cell ?? null, lines: [], chars: [], lined: once(() => linedParagraph(layout, t.slide, t.paragraph)), linedSlide: () => linedSlide(layout, t.slide), cellBox: () => cellBoxOf(layout, t) };
      out.push(cur);
    }
    cur.lines.push(t);
    const chars = Array.from(t.text);
    // A line break between two lines is in neither line's text: it reads as U+000B, as in the
    // typing session, so that saving the paragraph keeps the break.
    while (cur.chars.length < t.start) cur.chars.push(LINE_BREAK);
    chars.forEach((c, i) => (cur!.chars[t.start + i] = c));
  }
  return out;
}

/** What typing over a slide draws for `text`, which paragraph `p` had other text for: letter by
 * letter, in capitals where the slide has them. What is typed looks like the letter it is taken
 * to go on from, as the file will have it. */
export function drawnChars(p: SlideParagraph | null, text: string): string[] {
  const now = Array.from(text);
  const capitals = new Set<number>();
  for (const l of p?.lines ?? []) for (const r of l.runs ?? []) if (r.capitals) for (let k = r.start; k < r.end; k++) capitals.add(k);
  if (!p || !capitals.size) return now;
  const old = p.chars;
  const shorter = Math.min(old.length, now.length);
  let head = 0;
  while (head < shorter && old[head] === now[head]) head++;
  let tail = 0;
  while (tail < shorter - head && old[old.length - 1 - tail] === now[now.length - 1 - tail]) tail++;
  const typed = capitals.has(head < old.length - tail ? head : Math.max(0, head - 1));
  return now.map((c, k) => {
    const same = k < head ? k : k >= now.length - tail ? k - now.length + old.length : -1;
    return (same < 0 ? typed : capitals.has(same)) ? c.toUpperCase() : c;
  });
}

/** Rectangles of characters `[a, b)` of a paragraph, line by line; a line of turned text is its whole box. */
export function rangeRects(p: SlideParagraph, a: number, b: number): SlidePtRect[] {
  const lined = p.lined?.();
  const [from, to] = lined ? [placeIn(lined, a, "after"), placeIn(lined, b, "before")] : [];
  const story = lined?.pages(0)?.pieces[lined.piece].story;
  const rects = lined && from && to && story !== undefined && a < b ? selectionRects(lined.pages, story, from, to, 0) : null;
  if (rects && !isAsk(rects)) return rects;
  return p.lines.filter((l) => Math.max(a, l.start) < Math.min(b, l.start + Array.from(l.text).length)).map((l) => l.rect);
}

/** Every match of `query` across the slides, slide by slide (empty query: none). */
export function findInSlides(paragraphs: SlideParagraph[], query: string): SlideHit[] {
  const needle = foldWithMap(query).folded.trim();
  if (!needle) return [];
  const hits: SlideHit[] = [];
  // A slide is searched once, not once for each of its paragraphs.
  const found = new Map<LinedSlide, Map<number, TextFound[]>>();
  const search = (all: LinedSlide) => {
    const of = new Map<number, TextFound[]>();
    for (const f of findOnPage(all.pages, all.texts, 0, query)) {
      const list = of.get(f.from.paragraph);
      if (list) list.push(f);
      else of.set(f.from.paragraph, [f]);
    }
    found.set(all, of);
    return of;
  };
  for (const p of paragraphs) {
    const all = p.linedSlide?.();
    if (all?.pieceOf.has(p.paragraph)) {
      for (const f of (found.get(all) ?? search(all)).get(p.paragraph) ?? []) hits.push({ slide: p.slide, shape: p.shape, get rects() { return f.rects; } });
      continue;
    }
    const text = p.chars.join("").replace(BREAKS, " ");
    // UTF-16 index → character index.
    const charAt: number[] = [];
    p.chars.forEach((c, i) => {
      for (let k = 0; k < c.length; k++) charAt.push(i);
    });
    const { folded, map } = foldWithMap(text);
    let from = 0;
    for (;;) {
      const at = folded.indexOf(needle, from);
      if (at < 0) break;
      const a = charAt[map[at]];
      const b = charAt[map[at + needle.length - 1]] + 1;
      hits.push({ slide: p.slide, shape: p.shape, get rects() { return rangeRects(p, a, b); } });
      from = at + needle.length;
    }
  }
  return hits;
}

/** Where a reference goes: a slide (0-based) and, for a quote, its match or, for a shape
 * (`#s2:shape=Title 1`), its box; `unsupported` for kinds a deck has no place for. A
 * quote or a shape the slide does not have falls back to the slide. */
export function resolveSlideTarget(
  layout: PptxSlideLayout,
  paragraphs: SlideParagraph[],
  target: DocumentTarget,
): { slide: number; hit: SlideHit | null; shape?: SlidePtRect } | "unsupported" | null {
  if (target.kind === "slide") {
    const i = target.slide - 1;
    if (i < 0 || i >= layout.slideCount) return null;
    if (target.quote) {
      const reading = readingOrder(layout, i);
      const m = findOnSlide(reading, target.quote);
      if (m) return { slide: i, hit: { slide: i, shape: reading.blocks[reading.lines[m[0].line].block].shape, rects: selRects(reading, m[0], m[1]) } };
    }
    const shape = target.shape ? findShape(layout, i, target.shape) : null;
    return shape ? { slide: i, hit: null, shape: shape.rect } : { slide: i, hit: null };
  }
  if (target.kind === "quote") {
    const hit = findInSlides(paragraphs, target.quote)[0];
    return hit ? { slide: hit.slide, hit } : null;
  }
  return "unsupported";
}

/** A slide's text as plain lines: one per paragraph, in drawing order. */
export function slidePlainText(paragraphs: SlideParagraph[], slide: number): string {
  return paragraphs
    .filter((p) => p.slide === slide)
    .map((p) => p.chars.join("").replace(BREAKS, " ").trim())
    .filter(Boolean)
    .join("\n");
}
