/**
 * Text of one slide in reading order, for selection, copy and slide places: the
 * laid-out lines Rust sends (`pptx_slide_layout`) grouped into blocks (consecutive lines of one
 * top-level shape in drawing order), the blocks ordered top to bottom then left to right, the
 * lines of a block in drawing order. A caret is a line of that order and a character index in
 * the line; carets compare by line, then index.
 *
 * The text of a shape or of a table cell is one text. Where a point or a caret is in it and which
 * characters a selection takes there, the layout's own lines say (`linedSlide`), with the lookups
 * a document's page uses. From one text to the next the slide goes on in its own reading order.
 * Turned text has no such lines: a line of it is taken whole.
 */
import { foldWithMap } from "../text/fold";
import type { PptxSlideLayout, SlidePtRect, SlideShapeInfo, SlideTextInfo } from "./types";
import { classOf } from "../text/words";
import { decodeLinkedPage } from "../text/links";
import { isAsk, lastUpTo, letterUnder, lineUnder, nearest, placeOn, selectionRects, spotOf, type LinkedPage, type LinkedPages, type Spot, type TextPlace } from "../text/lines";
import { textBetween, type PieceTexts } from "../text/find";
import { wordUnder } from "../text/follow";

/** The text of a slide as the layout laid it out: a page of its own, number 0, with a piece for each paragraph. */
export interface LinedSlide {
  pages: LinkedPages;
  page: LinkedPage;
  texts: PieceTexts;
  /** The piece of a paragraph, by its number on the slide. */
  pieceOf: Map<number, number>;
}

export interface ReadLine {
  info: SlideTextInfo;
  /** Where it is in the layout's lines; null for turned text. */
  at: { piece: number; line: number } | null;
  /** The line's characters (Unicode scalar values, as `start` counts). */
  chars: string[];
  block: number;
}

export interface ReadBlock {
  shape: string;
  /** The box around the block's lines. */
  rect: SlidePtRect;
}

export interface SlideReading {
  slide: number;
  lines: ReadLine[];
  blocks: ReadBlock[];
  lined: LinedSlide | null;
}

export interface SlideCaret {
  line: number;
  index: number;
}

/** Tops closer than this (points) read as one row: left to right. */
const ROW_TOLERANCE = 2;
/** A press this close (points) to a block or a line still lands on it. */
const NEAR = 4;

function union(a: SlidePtRect, b: SlidePtRect): SlidePtRect {
  const x = Math.min(a.x, b.x);
  const y = Math.min(a.y, b.y);
  return { x, y, w: Math.max(a.x + a.w, b.x + b.w) - x, h: Math.max(a.y + a.h, b.y + b.h) - y };
}

function inside(r: SlidePtRect, x: number, y: number, pad = 0): boolean {
  return x >= r.x - pad && x <= r.x + r.w + pad && y >= r.y - pad && y <= r.y + r.h + pad;
}

const decoded = new WeakMap<PptxSlideLayout, Map<number, { block: string; lined: LinedSlide | null }>>();

/** The lines and links the layout has for a slide, read when they are first asked for; null without. */
export function linedSlide(layout: PptxSlideLayout, slide: number): LinedSlide | null {
  const block = layout.lines?.[slide];
  if (!block) return null;
  const known = decoded.get(layout) ?? new Map<number, { block: string; lined: LinedSlide | null }>();
  decoded.set(layout, known);
  const hit = known.get(slide);
  if (hit?.block === block) return hit.lined;
  let lined: LinedSlide | null = null;
  try {
    lined = readLines(layout, slide, block);
  } catch (e) {
    // Without them a line is taken whole: too much, but never a wrong place.
    console.error("slide lines", e);
  }
  known.set(slide, { block, lined });
  return lined;
}

function readLines(layout: PptxSlideLayout, slide: number, block: string): LinedSlide {
  const { linked: page } = decodeLinkedPage(Uint8Array.from(atob(block), (c) => c.charCodeAt(0)));
  const pieceOf = new Map(page.pieces.map((p, i) => [p.paragraph, i]));
  const chars: string[][] = page.pieces.map(() => []);
  for (const t of layout.texts) {
    const own = t.slide === slide ? chars[pieceOf.get(t.paragraph) ?? -1] : undefined;
    if (!own) continue;
    // A line break is in no line's text.
    while (own.length < t.start) own.push("\n");
    own.push(...Array.from(t.text).slice(own.length - t.start));
  }
  const texts = page.pieces.map((p, i) => chars[i].slice(p.lines[0]?.start ?? 0).join(""));
  return { pages: (n) => (n === 0 ? page : null), page, texts: (n) => (n === 0 ? texts : null), pieceOf };
}

/** The slide with the lines of some pieces only: what a point means there. The numbers stay. */
export function onlyPieces({ page }: LinedSlide, keep: (piece: number) => boolean): LinkedPages {
  const own = { ...page, pieces: page.pieces.map((p, i) => (keep(i) ? p : { ...p, lines: [], links: [] })) };
  return (n) => (n === 0 ? own : null);
}

/** The place before the character at `offset` of a line, or before the one it is a part of. */
export const placeAt = (s: Spot, offset: number): TextPlace => placeOn(s, Math.max(0, lastUpTo(s.last + 1, (i) => s.line.offsets[i], offset)));

/** The text of slide `slide` (0-based) in reading order. */
export function readingOrder(layout: PptxSlideLayout, slide: number): SlideReading {
  /** `text`: the box of the lines that are not empty, which says where the shape is read. */
  const groups: { shape: string; rect: SlidePtRect; text: SlidePtRect | null; lines: SlideTextInfo[] }[] = [];
  for (const t of layout.texts) {
    if (t.slide !== slide) continue;
    const g = groups[groups.length - 1];
    const text = t.text ? t.rect : null;
    if (g && g.shape === t.shape) {
      g.lines.push(t);
      g.rect = union(g.rect, t.rect);
      g.text = g.text && text ? union(g.text, text) : (g.text ?? text);
    } else groups.push({ shape: t.shape, rect: t.rect, text, lines: [t] });
  }
  const order = groups.map((g, i) => ({ g, i, box: g.text ?? g.rect }));
  order.sort((a, b) => {
    const dy = a.box.y - b.box.y;
    if (Math.abs(dy) > ROW_TOLERANCE) return dy;
    return a.box.x - b.box.x || a.i - b.i;
  });
  const lines: ReadLine[] = [];
  const blocks: ReadBlock[] = [];
  const lined = linedSlide(layout, slide);
  const at = (t: SlideTextInfo) => {
    const piece = lined?.pieceOf.get(t.paragraph) ?? -1;
    const line = lined?.page.pieces[piece]?.lines.findIndex((l) => l.start === t.start) ?? -1;
    return line < 0 ? null : { piece, line };
  };
  order.forEach(({ g }, block) => {
    blocks.push({ shape: g.shape, rect: g.rect });
    for (const info of g.lines) lines.push({ info, at: at(info), chars: Array.from(info.text), block });
  });
  return { slide, lines, blocks, lined };
}

export function compareSlideCarets(a: SlideCaret, b: SlideCaret): number {
  return a.line - b.line || a.index - b.index;
}

/** Line `i` in the layout's lines; null for turned text. */
function spotAt(r: SlideReading, i: number): Spot | null {
  const at = r.lines[i]?.at;
  const s = at && r.lined ? spotOf(r.lined.pages, { page: 0, ...at }) : null;
  return s && !isAsk(s) ? s : null;
}

/** The caret at a place of the layout's lines. */
function caretOf(r: SlideReading, p: TextPlace): SlideCaret | null {
  const line = r.lines.findIndex((l) => l.at?.piece === p.piece && l.at.line === p.line);
  return line < 0 ? null : { line, index: Math.min(p.offset - r.lines[line].info.start, r.lines[line].chars.length) };
}

/** The caret index in a line nearest to slide x (turned text: its start or its end). */
function indexAt(r: SlideReading, i: number, x: number): number {
  const l = r.lines[i];
  const n = l.chars.length;
  const s = spotAt(r, i);
  const k = s && nearest(s, x);
  if (s && k !== null) return Math.min(n, s.line.offsets[k] - l.info.start);
  const box = l.info.rect;
  return x < box.x + box.w / 2 ? 0 : n;
}

/** The line of `which` (indexes into the reading) nearest to a point: nearest in y first (a
 * point below every line is the last one's), then in x. */
function nearestLine(r: SlideReading, which: number[], x: number, y: number): number | null {
  let best: number | null = null;
  let score = Infinity;
  for (const i of which) {
    const b = r.lines[i].info.rect;
    const dx = x < b.x ? b.x - x : x > b.x + b.w ? x - (b.x + b.w) : 0;
    const dy = y < b.y ? b.y - y : y > b.y + b.h ? y - (b.y + b.h) : 0;
    const s = dy * 1e4 + dx;
    if (s < score) {
      score = s;
      best = i;
    }
  }
  return best;
}

/**
 * The caret at a slide point. `start`: only on text (a block's box or the box of the shape that
 * holds it, a little slack around), so a press on an empty part of the slide selects nothing;
 * otherwise (a drag) the nearest line of the slide.
 */
export function caretAt(r: SlideReading, x: number, y: number, start: boolean, shapes: SlideShapeInfo[] = []): SlideCaret | null {
  if (!r.lines.length) return null;
  let which = r.lines.map((_, i) => i);
  if (start) {
    const hit = r.blocks.findIndex((b) => inside(b.rect, x, y, NEAR));
    const block =
      hit >= 0
        ? hit
        : r.blocks.findIndex((b) => shapes.some((s) => s.id === b.shape && inside(s.rect, x, y)));
    if (block < 0) return null;
    which = which.filter((i) => r.lines[i].block === block);
  }
  const line = lineInText(r, which, x, y, start) ?? nearestLine(r, which, x, y);
  return line === null ? null : { line, index: indexAt(r, line, x) };
}

/** The line of the text a point is in: of the table cell around it or, for a press, of the shape. A drag
 * from one text to another goes by the nearest line of the slide. */
function lineInText(r: SlideReading, which: number[], x: number, y: number, press: boolean): number | null {
  const own = new Set(which.flatMap((i) => r.lines[i].at?.piece ?? []));
  if (!r.lined || !own.size) return null;
  const inCell = [...own].some((i) => {
    const cell = r.lined!.page.pieces[i].cell;
    return cell && inside(cell, x, y);
  });
  if (!press && !inCell) return null;
  const s = lineUnder(onlyPieces(r.lined, (i) => own.has(i)), 0, x, y);
  if (!s || isAsk(s)) return null;
  return r.lines.findIndex((l) => l.at?.piece === s.at.piece && l.at.line === s.at.line);
}

/** The character under a point (a double or triple click): only on a line's box. */
export function charAt(r: SlideReading, x: number, y: number): SlideCaret | null {
  const line = r.lines.findIndex((l) => inside(l.info.rect, x, y, 1));
  if (line < 0) return null;
  const l = r.lines[line];
  if (!l.chars.length) return null;
  const s = spotAt(r, line);
  const index = s ? s.line.offsets[letterUnder(s, x)] - l.info.start : indexAt(r, line, x);
  return { line, index: Math.min(l.chars.length - 1, Math.max(0, index)) };
}

/** The word under a point, with the spaces after it (a double click); null off the text. */
export function wordAt(r: SlideReading, x: number, y: number): [SlideCaret, SlideCaret] | null {
  const c = charAt(r, x, y);
  const at = c && r.lines[c.line].at;
  const w = at && r.lined ? wordUnder(onlyPieces(r.lined, (i) => i === at.piece), 0, x, y) : null;
  const [from, to] = w && !isAsk(w) ? [caretOf(r, w.from), caretOf(r, w.to)] : [];
  if (from && to) return [from, to];
  return c && wordOf(r, c);
}

function wordOf(r: SlideReading, c: SlideCaret): [SlideCaret, SlideCaret] {
  const chars = r.lines[c.line]?.chars ?? [];
  const kind = (i: number) => classOf((k) => chars[k], i);
  const k = kind(c.index);
  let a = c.index;
  let b = c.index + 1;
  if (k !== "other") {
    while (a > 0 && kind(a - 1) === k) a--;
    while (b < chars.length && kind(b) === k) b++;
  }
  return [
    { line: c.line, index: a },
    { line: c.line, index: b },
  ];
}

/** The paragraph around a character (a triple click): its lines in the same block. */
export function paragraphAt(r: SlideReading, c: SlideCaret): [SlideCaret, SlideCaret] {
  const same = (i: number) => r.lines[i] && r.lines[i].block === r.lines[c.line].block && r.lines[i].info.paragraph === r.lines[c.line].info.paragraph;
  let first = c.line;
  let last = c.line;
  while (first > 0 && same(first - 1)) first--;
  while (last < r.lines.length - 1 && same(last + 1)) last++;
  return [
    { line: first, index: 0 },
    { line: last, index: r.lines[last].chars.length },
  ];
}

/** What goes between two lines read one after the other: a space inside a paragraph (a
 * wrapped line), a tab between cells of one table row (same shape, side by side), else a line
 * break. */
function separator(a: ReadLine, b: ReadLine, aText: string, bText: string): string {
  if (a.block === b.block && a.info.paragraph === b.info.paragraph) return /\s$/.test(aText) || /^\s/.test(bText) ? "" : " ";
  const ra = a.info.rect;
  const rb = b.info.rect;
  const sideBySide = a.block === b.block && rb.x >= ra.x + ra.w - 0.5 && Math.min(ra.y + ra.h, rb.y + rb.h) - Math.max(ra.y, rb.y) > Math.min(ra.h, rb.h) / 2;
  return sideBySide ? "\t" : "\n";
}

interface TextPart {
  first: ReadLine;
  last: ReadLine;
  text: string;
}

function joinParts(parts: TextPart[]): string {
  let out = "";
  parts.forEach((p, i) => {
    if (i > 0) out += separator(parts[i - 1].last, p.first, parts[i - 1].text, p.text);
    out += p.text;
  });
  return out;
}

/** Part of a selection: lines of one text (shape or cell), or a line of turned text. */
interface Stretch {
  from: SlideCaret;
  to: SlideCaret;
  /** The same in the layout's lines. */
  places: { story: string; a: TextPlace; b: TextPlace } | null;
}

/** What two carets (ordered) take, text by text. */
function stretches(r: SlideReading, a: SlideCaret, b: SlideCaret): Stretch[] {
  const out: Stretch[] = [];
  for (let line = a.line; line <= b.line; line++) {
    const from = { line, index: line === a.line ? a.index : 0 };
    const to = { line, index: line === b.line ? b.index : r.lines[line].chars.length };
    const s = spotAt(r, line);
    const place = (c: SlideCaret) => placeAt(s!, r.lines[line].info.start + c.index);
    const before = out[out.length - 1];
    if (s && before?.places?.story === s.piece.story) [before.to, before.places.b] = [to, place(to)];
    else out.push({ from, to, places: s && { story: s.piece.story, a: place(from), b: place(to) } });
  }
  return out;
}

/** The text between two carets (ordered), lines joined as `separator` says. */
export function rangeText(r: SlideReading, a: SlideCaret, b: SlideCaret): string {
  const parts = stretches(r, a, b).map(({ from, to, places }): TextPart => {
    const [first, last] = [r.lines[from.line], r.lines[to.line]];
    const t = places && r.lined ? textBetween(r.lined.pages, r.lined.texts, places.a, places.b) : null;
    if (t && !isAsk(t)) return { first, last, text: t.text };
    const lines = r.lines.slice(from.line, to.line + 1).map((l, i): TextPart => {
      const line = from.line + i;
      return { first: l, last: l, text: l.chars.slice(line === from.line ? from.index : 0, line === to.line ? to.index : l.chars.length).join("") };
    });
    return { first, last, text: joinParts(lines) };
  });
  return joinParts(parts);
}

/** The boxes between two carets (ordered), line by line; a turned line is its whole box. */
export function rangeRects(r: SlideReading, a: SlideCaret, b: SlideCaret): SlidePtRect[] {
  return stretches(r, a, b).flatMap(({ from, to, places }) => {
    const rects = places && r.lined ? selectionRects(r.lined.pages, places.story, places.a, places.b, 0) : null;
    if (rects && !isAsk(rects)) return rects;
    return r.lines.slice(from.line, to.line + 1).flatMap(({ info, chars }, i) => {
      const line = from.line + i;
      const taken = (line === to.line ? to.index : chars.length) - (line === from.line ? from.index : 0);
      return taken > 0 ? [info.rect] : [];
    });
  });
}

/** The first match of a quote on the slide, across lines and shapes (case and whitespace
 * folded, as quotes are): its carets. */
export function findOnSlide(r: SlideReading, quote: string): [SlideCaret, SlideCaret] | null {
  const needle = foldWithMap(quote).folded.trim();
  if (!needle || !r.lines.length) return null;
  // The slide's text with, for every UTF-16 unit, its caret.
  let text = "";
  const at: SlideCaret[] = [];
  r.lines.forEach((l, i) => {
    if (i > 0) {
      text += " ";
      at.push({ line: i, index: 0 });
    }
    l.chars.forEach((c, k) => {
      text += c;
      for (let u = 0; u < c.length; u++) at.push({ line: i, index: k });
    });
  });
  const { folded, map } = foldWithMap(text);
  const hit = folded.indexOf(needle);
  if (hit < 0) return null;
  const first = at[map[hit]];
  const last = at[map[hit + needle.length - 1]];
  return [first, { line: last.line, index: last.index + 1 }];
}

// ─── Shapes ───

/** The slide's shapes from the layout (empty for a layout without them). */
export function shapesOf(layout: PptxSlideLayout, slide: number): SlideShapeInfo[] {
  return layout.slides[slide]?.shapes ?? [];
}

/** The top-most shape under a point. */
export function shapeAt(layout: PptxSlideLayout, slide: number, x: number, y: number): SlideShapeInfo | null {
  const shapes = shapesOf(layout, slide);
  for (let i = shapes.length - 1; i >= 0; i--) if (inside(shapes[i].rect, x, y)) return shapes[i];
  return null;
}

/** How a place names a shape: its name when no other shape of the slide has it, else its id. */
export function shapeKey(layout: PptxSlideLayout, slide: number, shape: SlideShapeInfo): string {
  const name = shape.name.trim();
  if (name && shapesOf(layout, slide).filter((s) => s.name.trim() === name).length === 1) return name;
  return shape.id || name;
}

/** The shape a place names (by name, else by id); null when the slide has none such. */
export function findShape(layout: PptxSlideLayout, slide: number, key: string): SlideShapeInfo | null {
  const k = key.trim();
  const shapes = shapesOf(layout, slide);
  return shapes.find((s) => s.name.trim() === k) ?? shapes.find((s) => s.id === k) ?? null;
}

/** The text of a shape: its lines, in reading order. */
export function shapeText(r: SlideReading, shapeId: string): string {
  const parts = r.blocks.flatMap(({ shape }, block): TextPart[] => {
    if (shape !== shapeId) return [];
    const from = r.lines.findIndex((l) => l.block === block);
    const to = from + r.lines.filter((l) => l.block === block).length - 1;
    return [{ first: r.lines[from], last: r.lines[to], text: rangeText(r, { line: from, index: 0 }, { line: to, index: r.lines[to].chars.length }) }];
  });
  return joinParts(parts).trim();
}

/** The slide's text in reading order. */
export function slideText(r: SlideReading): string {
  if (!r.lines.length) return "";
  const last = r.lines.length - 1;
  return rangeText(r, { line: 0, index: 0 }, { line: last, index: r.lines[last].chars.length }).trim();
}
