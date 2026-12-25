/**
 * Which rows of a typed text may stand elsewhere in the new pages: at the page's lower edge, where the layout
 * keeps lines and paragraphs together, at its top, when what stands there gets shorter, and in what grows upwards. The page knows of neither, so it draws no
 * caret there until those pages come.
 */
import type { DocxFragmentInfo, DocxPtRect } from "./types";
import { NEXT_PARAGRAPH, type Row } from "./typedRows";
import { cpLength } from "./typingModel";

export interface TypedBox {
  frag: DocxFragmentInfo;
  absorb: DocxFragmentInfo[];
  painted: Row[];
  rows: Row[];
  /** What the box gains in height. */
  growth: number;
  /** Of all rows. */
  text: string;
  /** The first row below the page's body. */
  over?: Row;
}

export interface PageEdge {
  /** The boxes of the page. */
  frags: DocxFragmentInfo[];
  /** The first paragraph that is not of the body. */
  stories: number;
  /** Where the body ends. */
  end: number;
  /** The text stands on the lower end of its room, or may: a footnote, a footer, a text box. */
  upward: boolean;
  /** An endnote: it goes on over pages as the body does, but the page is not told what keeps its lines and paragraphs
   * together. */
  untold?: boolean;
}

/** The number of a footnote may be on the row: a raised letter. The note stands on the page of its number, so the
 * body ends elsewhere once that goes to another page. */
const noted = (r: Row) => r.letters.some((l) => l.look.shift < 0);

/** Less is no change of height. */
const EPS = 0.5;

/** The room above and below the text of the cell, points. */
function roomIn(cell: DocxPtRect, frags: DocxFragmentInfo[]): [number, number] {
  const inside = frags.filter((f) => f.cell && f.cell.x === cell.x && f.cell.y === cell.y);
  return [Math.min(...inside.map((f) => f.rect.y)) - cell.y, cell.y + cell.h - Math.max(...inside.map((f) => f.rect.y + f.rect.h))];
}

/** A cell's text is not at its top, or that cannot be told: more room above it than below. */
function lowInCell(b: TypedBox, frags: DocxFragmentInfo[]): boolean {
  if (!b.frag.cell) return false;
  const [above, below] = roomIn(b.frag.cell, frags);
  const line = b.painted[0] ? b.painted[0].bottom - b.painted[0].top : b.frag.rect.h;
  return above > line * 0.75 && above > below - 2;
}

/** It stands first on its page or in its column, where it went because it did not fit before: shorter, it may. So do
 * paragraphs above it that stay with it, when more than its first lines had to fit with them. */
function mayGoBack({ frag, rows }: Pick<TypedBox, "frag" | "rows">, body: DocxFragmentInfo[]): boolean {
  if (!frag.cell && frag.start > 0) return false;
  const { x, y, w } = frag.cell ?? frag.rect;
  const beside = (f: DocxFragmentInfo) => f.rect.x < x + w && f.rect.x + f.rect.w > x;
  const above = body.filter((f) => beside(f) && f.rect.y + f.rect.h <= y + EPS);
  const whole = !!frag.cell || !!frag.keepLines || !!frag.keepNext || rows.length < 2;
  if (above.length && !(whole && above.every((f) => f.keepNext))) return false;
  return frag.page > 0 || body.some((f) => !f.cell && f.rect.x + f.rect.w <= x);
}

/** The same after an Enter: what it leaves of the paragraph is shorter, however much the two take. `rows`: of all its
 * boxes, `had`: how many the page has. `room`: below the paragraph before it, on the page or in the column it stands on;
 * null: not known. */
export function enterMayGoBack(b: Pick<TypedBox, "frag" | "rows" | "text">, had: number, { frags, stories, untold }: Pick<PageEdge, "frags" | "stories" | "untold">, room: number | null): boolean {
  const end = Array.from(b.text).indexOf(NEXT_PARAGRAPH);
  const rows = b.rows.filter((r) => r.from <= end);
  if (end < 0 || !rows.length || rows.length >= had) return false;
  if (b.frag.paragraph >= stories) return !!untold;
  if (room !== null && room + EPS < rows[0].bottom - rows[0].top) return false;
  return mayGoBack({ ...b, rows }, frags.filter((f) => f.paragraph < stories && f !== b.frag));
}

/** How far down goes what has to fit on the page with `frag`, of the boxes `below` it: the first lines of the next
 * one, and with "keep with next" all there is up to one that does not have it. `line`: the height of a line. */
function reach(frag: DocxFragmentInfo, below: DocxFragmentInfo[], line: number): number {
  let end = 0;
  for (const f of below) {
    const { y, h } = f.cell ?? f.rect;
    const whole = frag.keepNext && (f.keepNext || f.keepLines || f.cell);
    end = Math.max(end, whole ? y + h : f.rect.y + Math.min(f.rect.h, line * 2));
    if (!frag.keepNext || !f.keepNext) break;
  }
  return end;
}

export function unsureRows(b: TypedBox, p: PageEdge): Row[] {
  const { frag, rows, over } = b;
  if (!rows.length) return [];
  const bottom = rows[rows.length - 1].bottom;
  const was = Math.max(frag.rect.y + frag.rect.h, ...b.absorb.map((f) => f.rect.y + f.rect.h), ...b.painted.map((r) => r.bottom));
  const grown = Math.max(b.growth, bottom - was);
  if ((p.upward || lowInCell(b, p.frags)) && (grown > EPS || b.growth < -EPS)) return rows;
  if (p.untold) {
    const low = Math.max(was, ...p.frags.filter((f) => f.rect.y >= was - EPS && f.rect.y < p.end).map((f) => f.rect.y + f.rect.h));
    return over || b.growth < -EPS || (grown > EPS && low + grown > p.end + EPS) ? rows : [];
  }
  const body = p.frags.filter((f) => f.paragraph < p.stories && f !== frag && !b.absorb.includes(f));
  if (b.growth < -EPS && frag.paragraph < p.stories && mayGoBack(b, body)) return rows;
  if (grown <= EPS) return over ? fromEdge(b, over) : [];
  const line = rows[0].bottom - rows[0].top;
  const byTop = (x: DocxFragmentInfo, y: DocxFragmentInfo) => x.rect.y - y.rect.y;
  // A table row goes to the next page whole or in parts.
  if (frag.cell) {
    const [above, room] = roomIn(frag.cell, p.frags);
    const end = frag.cell.y + frag.cell.h;
    const taller = Math.max(0, grown - Math.max(0, room - above));
    if (over || end + taller > p.end + EPS) return rows;
    // Or with the rows below it, which no longer fit.
    const next = frag.keepNext && taller > EPS ? body.filter((f) => f.cell && f.cell.y >= end - EPS).sort(byTop) : [];
    return next.length && reach(frag, next, line) + taller > p.end + EPS ? rows : [];
  }
  const below = body.filter((f) => f.rect.y >= was - EPS && f.rect.x < frag.rect.x + frag.rect.w && f.rect.x + f.rect.w > frag.rect.x).sort(byTop);
  if (over) {
    // What does not fit a column goes to the next one, not to the next page.
    const columns = body.some((f) => !f.cell && f.rect.x >= frag.rect.x + frag.rect.w);
    // It may be kept with the paragraph below it.
    return columns || below.length ? rows : fromEdge(b, over);
  }
  // The paragraph below no longer fits: this one may be kept with it.
  return below.length && reach(frag, below, line) + grown > p.end + EPS ? rows : [];
}

/** The rows that go to the next page although they still fit, with their neighbours; all of a paragraph
 * whose lines are kept together, which an Enter's new one is too. */
function fromEdge(b: TypedBox, over: Row): Row[] {
  const fits = b.rows.indexOf(over);
  const kept = keptAt(b, fits);
  const go = b.rows.slice(kept);
  return kept === fits && !go.some(noted) ? [] : go;
}

/** The first row to go to the next page when `rows[at]` is the first that does not fit. With widow control no line
 * stays or goes alone. */
function keptAt({ frag, rows, text }: Pick<TypedBox, "frag" | "rows" | "text">, at: number): number {
  const over = rows[at];
  if (!over) return at;
  let start = 0;
  for (const part of text.split(NEXT_PARAGRAPH)) {
    const next = start + cpLength(part) + 1;
    if (over.from < next) break;
    start = next;
  }
  const first = Math.max(0, rows.findIndex((r) => r.from >= start));
  const fits = at - first;
  const next = rows.findIndex((r, i) => i > first && r.from > start && isStart(text, r.from));
  const left = (next < 0 ? rows.length : next) - first - fits;
  let kept = left === 1 && !frag.loneLines ? Math.max(0, fits - 1) : fits;
  const begins = first > 0 || rows[0].from === start;
  if (begins && ((kept === 1 && !frag.loneLines) || frag.keepLines || frag.keepNext)) kept = 0;
  // The one before it in this box goes along.
  return frag.keepNext && first > 0 && kept === 0 ? 0 : first + kept;
}

export interface BoxEnd {
  frag: DocxFragmentInfo;
  /** The lines the page has in the box, and how many in the boxes after it. */
  painted: Row[];
  after: number;
  /** The rows from the box on, one below the other from its top. */
  rows: Row[];
  text: string;
  /** Where the page's body ends. */
  end: number;
  /** Where the box ends is not known, only that its lines fit: in a column, whose height may be another one, or a cell. */
  loose: boolean;
  /** As in `PageEdge`. */
  untold?: boolean;
}

/** How many of the rows stay in a box that is not the paragraph's last one, and the first row of which only the new
 * pages tell where it stands; `null` without rows of the page. */
export function boxEnd({ frag, painted, after, rows, text, end, loose, untold }: BoxEnd): { keep: number; doubt: number } | null {
  const had = painted.length;
  if (!had) return null;
  const bottom = painted[had - 1].bottom;
  const all = { keep: had, doubt: Infinity };
  if (rows.length === had + after && Math.abs(rows[had - 1].bottom - bottom) <= EPS) return all;
  if (untold) return { keep: Math.min(had, rows.length), doubt: 0 };
  const fitting = (y: number) => {
    const k = rows.findIndex((r) => r.bottom > y + EPS);
    return k < 0 ? rows.length : k;
  };
  const ends = new Set<number>();
  for (let k = fitting(loose ? bottom : end); k <= fitting(end); k++) ends.add(keptAt({ frag, rows, text }, k));
  const [least = 0] = [...ends].sort((a, b) => a - b);
  // Those of the page may stand lower by now, by the lines typed above them.
  const here = Math.max(had + Math.max(0, rows.length - had - after), least);
  const moved = rows.slice(Math.min(had, least), here).some(noted);
  // One that comes from the next page may have no room for its note, and takes the line above it along.
  if (moved && least > had) return { keep: had, doubt: 0 };
  if (ends.size === 1 && least > 0) return { keep: least, doubt: moved ? least : Infinity };
  return { keep: Math.min(had, rows.length), doubt: Math.min(had, least) };
}

const isStart = (text: string, at: number) => Array.from(text)[at - 1] === NEXT_PARAGRAPH;
