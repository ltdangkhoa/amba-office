/**
 * Pure helpers of typing on a slide: which paragraph a point or the selection names,
 * the caret, its moves up and down and the word at a point (looked up in the layout's lines, as on
 * a document's page; turned text has none and is taken line by line), code point <-> UTF-16
 * offsets of the textarea, and the notice key of a refusal.
 * Offsets are Unicode scalar values (code points), as the layout's `start`.
 */
import type { SlideTextKey } from "./slideMessages";
import type { SlideTextRefusal, PptxSlideLayout, SlidePtRect, SlideTextInfo } from "./types";
import { shapeAt, type SlideCaret, type SlideReading } from "./slideSelection";
import { caretBar, isAsk, nearest, placeOn, spotOf } from "../text/lines";
import { classOf } from "../text/words";
import { stepLine, wordUnder } from "../text/follow";
import { LINE_BREAK, placeIn, type SlideParagraph } from "./slideText";

/** Slack around a line's box, points, when a press looks for the paragraph it is on. */
const SLACK = 3;

const inside = (r: SlidePtRect, x: number, y: number, slack = 0) => x >= r.x - slack && x <= r.x + r.w + slack && y >= r.y - slack && y <= r.y + r.h + slack;

/** What Tab does in the paragraph being typed in: at the start (a caret before the first
 * character) it makes the paragraph one level deeper, as PowerPoint does; elsewhere it types a
 * tab character. Shift+Tab always goes one level up (a no-op at the top level). */
export function tabAction(shift: boolean, from: number, to: number): "deeper" | "shallower" | "tab" {
  if (shift) return "shallower";
  return from === 0 && to === 0 ? "deeper" : "tab";
}

/** A paragraph the user can type in: one of a text shape of the slide (top-level or in a
 * group) or of a table cell; the layout gives it an index in its text body. */
export function isEditable(p: SlideParagraph): boolean {
  return p.shapePara !== null && /^\d+$/.test(p.editShape);
}

/** Whether `p` is in the text body of shape `shape` (and table cell `cell`). */
export function sameBody(p: SlideParagraph, shape: number, cell: [number, number] | null): boolean {
  return p.editShape === String(shape) && String(p.cell) === String(cell);
}

function inCell(p: SlideParagraph, x: number, y: number): boolean {
  const box = p.cellBox?.();
  return !!box && inside(box, x, y);
}

/** The editable paragraph under a slide point: its line, else (a click in the shape's box) the
 * shape's paragraph nearest to it; in a table that of the cell under the point. */
export function editableParagraphAt(layout: PptxSlideLayout, paragraphs: SlideParagraph[], slide: number, x: number, y: number): SlideParagraph | null {
  const own = paragraphs.filter((p) => p.slide === slide && isEditable(p));
  const under = new Set(own.filter((p) => p.cell && inCell(p, x, y)));
  const beside = (p: SlideParagraph) => !!p.cell && !under.has(p) && [...under].some((q) => q.editShape === p.editShape);
  for (let i = own.length - 1; i >= 0; i--) {
    if (!beside(own[i]) && own[i].lines.some((l) => inside(l.rect, x, y, SLACK))) return own[i];
  }
  const shape = shapeAt(layout, slide, x, y);
  if (!shape) return null;
  let best: SlideParagraph | null = null;
  let score = Infinity;
  for (const p of own) {
    if (p.shape !== shape.id || beside(p)) continue;
    for (const l of p.lines) {
      const d = Math.abs(y - (l.rect.y + l.rect.h / 2));
      if (d < score) {
        score = d;
        best = p;
      }
    }
  }
  return best;
}

/** The first editable paragraph whose first line lies inside `rect` (a shape marked as a
 * place), in drawing order. */
export function firstParagraphIn(paragraphs: SlideParagraph[], slide: number, rect: SlidePtRect): SlideParagraph | null {
  return paragraphs.find((p) => p.slide === slide && isEditable(p) && p.lines[0] && inside(rect, p.lines[0].rect.x + 1, p.lines[0].rect.y + 1)) ?? null;
}

/** The union of a paragraph's lines. */
export function paragraphBox(p: SlideParagraph): SlidePtRect {
  const x0 = Math.min(...p.lines.map((l) => l.rect.x));
  const y0 = Math.min(...p.lines.map((l) => l.rect.y));
  const x1 = Math.max(...p.lines.map((l) => l.rect.x + l.rect.w));
  const y1 = Math.max(...p.lines.map((l) => l.rect.y + l.rect.h));
  return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}

/** Whether a point is on the paragraph (its lines, a little slack). */
export function onParagraph(p: SlideParagraph, x: number, y: number): boolean {
  return p.lines.some((l) => inside(l.rect, x, y, SLACK));
}

const lenOf = (l: SlideTextInfo) => Array.from(l.text).length;

/** A caret in a paragraph. The end of a line that goes on and the start of the next one are one
 * offset: `before` is the end of the upper line. */
export interface CaretAt {
  offset: number;
  side: "before" | "after";
}

/** The caret on line `i` of a paragraph nearest to x. */
export function caretOn(p: SlideParagraph, i: number, x: number): CaretAt {
  const l = p.lines[i];
  if (!l) return { offset: 0, side: "after" };
  const lined = p.lined?.();
  const line = lined?.pages(0)?.pieces[lined.piece].lines.findIndex((q) => q.start === l.start) ?? -1;
  const s = lined && line >= 0 ? spotOf(lined.pages, { page: 0, piece: lined.piece, line }) : null;
  const k = s && !isAsk(s) ? nearest(s, x) : null;
  if (s && !isAsk(s) && k !== null) return placeOn(s, k);
  return x < l.rect.x + l.rect.w / 2 ? { offset: l.start, side: "after" } : { offset: l.start + lenOf(l), side: "before" };
}

/** What is selected when a paragraph is entered; a caret can have its side and the x it keeps. */
export type Taken = [from: number, to: number, side?: CaretAt["side"], column?: number];

/** The caret coming into a paragraph with ↓ or ↑: on its first or last line. */
export function enterLine(p: SlideParagraph, dir: -1 | 1, column: number): Taken {
  const { offset, side } = caretOn(p, dir < 0 ? p.lines.length - 1 : 0, column);
  return [offset, offset, side, column];
}

/** The caret in the paragraph at a slide point: on the nearest line by height. */
export function caretAt(p: SlideParagraph, x: number, y: number): CaretAt {
  let line = 0;
  let score = Infinity;
  p.lines.forEach(({ rect }, i) => {
    const dy = Math.max(rect.y - y, y - (rect.y + rect.h), 0);
    if (dy < score) [score, line] = [dy, i];
  });
  return caretOn(p, line, x);
}

/** Puts the caret at `offset` of a text that changed: the side and the column it had were in the old one. */
export function setCaret(x: { from: number; to: number; side?: CaretAt["side"]; column?: number }, offset: number) {
  Object.assign(x, { from: offset, to: offset, side: undefined, column: undefined });
}

/** The index of the line a caret is on. After a line break the next line starts one offset later, so
 * the end of the line before it is a place of that line alone. */
function lineIndexOf(p: SlideParagraph, { offset, side }: CaretAt): number {
  const i = p.lines.findIndex((l, k) => {
    const end = l.start + lenOf(l);
    return offset < end || (offset === end && (side === "before" || !(p.lines[k + 1]?.start <= offset)));
  });
  return i < 0 ? p.lines.length - 1 : i;
}

/** The caret's rectangle (zero width), in slide points. */
export function caretRect(p: SlideParagraph, offset: number, side: CaretAt["side"] = "after"): SlidePtRect {
  const lined = p.lined?.();
  const place = lined && placeIn(lined, offset, side);
  const bar = place && caretBar(lined.pages, place);
  if (bar && !isAsk(bar)) return bar;
  const { rect, start } = p.lines[lineIndexOf(p, { offset, side })];
  return { x: offset <= start ? rect.x : rect.x + rect.w, y: rect.y, w: 0, h: rect.h };
}

/** Where ArrowUp / ArrowDown take a caret inside the paragraph, to the place nearest to `goalX`;
 * null on its first or last line. */
export function moveVertical(p: SlideParagraph, at: CaretAt, dir: -1 | 1, goalX: number): CaretAt | null {
  const lined = p.lined?.();
  const from = lined && placeIn(lined, at.offset, at.side);
  const s = from && spotOf(lined.pages, from);
  if (s && !isAsk(s)) {
    const inside = (dir > 0 ? s.links.down : s.links.up).some((t) => t.piece === lined!.piece);
    const to = inside ? stepLine(lined!.pages, from!, dir > 0 ? "forward" : "back", goalX) : null;
    return to && !isAsk(to) ? to : null;
  }
  const next = lineIndexOf(p, at) + dir;
  return p.lines[next] ? caretOn(p, next, goalX) : null;
}

/** The word at a point (a double click), without the space after it: what is typed next replaces
 * the word alone. On a space it is the word before it on the line, else the spaces. On an empty line
 * it is the caret there: a line break is never taken. */
export function wordRange(p: SlideParagraph, x: number, y: number): [number, number] {
  const lined = p.lined?.();
  const word = lined && wordUnder(lined.pages, 0, x, y);
  const found = word && !isAsk(word) ? word : null;
  if (found) {
    const a = found.from.offset;
    let b = found.to.offset;
    while (b > a && /\s/.test(p.chars[b - 1] ?? "")) b--;
    if (b > a) return [a, b];
  }
  const kind = (i: number) => (i < 0 || i >= p.chars.length || p.chars[i] === LINE_BREAK ? null : classOf((k) => p.chars[k], i));
  let a: number;
  if (found) {
    a = found.from.offset;
    if (a === found.to.offset) return [a, a];
    if (kind(a - 1)) a--;
  } else {
    // Turned text: the first or the last word of its line.
    const at = caretAt(p, x, y);
    const { start } = p.lines[lineIndexOf(p, at)];
    a = at.offset;
    if (at.side === "before" && a > start) a--;
    while (at.side === "before" && a > start && kind(a) === "space") a--;
  }
  let b = a;
  const own = kind(a);
  while (own && kind(b) === own) b++;
  while (own && kind(a - 1) === own) a--;
  return [a, b];
}

/** Code point offset of a UTF-16 index of `text`. */
export function cpIndex(text: string, utf16: number): number {
  return Array.from(text.slice(0, utf16)).length;
}

/** UTF-16 index of a code point offset of `text`. */
export function u16Index(text: string, cp: number): number {
  return Array.from(text).slice(0, cp).join("").length;
}

/** The key of the notice a refused edit shows. */
export function refusalKey(reason: SlideTextRefusal): SlideTextKey {
  switch (reason) {
    case "field":
      return "slides_text_refused_field";
    case "math":
      return "slides_text_refused_math";
    case "frame":
      return "slides_text_refused_frame";
    case "noText":
      return "slides_text_refused_notext";
    case "text":
      return "slides_text_refused_text";
    case "notFound":
      return "slides_text_refused_notfound";
    default:
      return "slides_text_refused_unsupported";
  }
}

/** Typed text with paragraph breaks and its caret (code points): the whole of it, and paragraph `k`, the
 * one the caret is in, with the caret's place in it. */
export function splitText(text: string, caret: number): { full: string; k: number; part: string; at: number } {
  const full = text.replace(/\r\n?/g, "\n");
  const parts = full.split("\n");
  let start = 0;
  let k = 0;
  for (; k < parts.length - 1; k++) {
    const n = Array.from(parts[k]).length;
    if (caret <= start + n) break;
    start += n + 1;
  }
  return { full, k, part: parts[k], at: Math.max(0, caret - start) };
}

/** The box around both. */
export function around(a: SlidePtRect, b: SlidePtRect): SlidePtRect {
  const [x, y] = [Math.min(a.x, b.x), Math.min(a.y, b.y)];
  return { x, y, w: Math.max(a.x + a.w, b.x + b.w) - x, h: Math.max(a.y + a.h, b.y + b.h) - y };
}

/** The paragraph a selection on slide `slide` ends in, when it can be typed in: the caret, and the range
 * when all of the selection is in it. */
export function paragraphOf(paragraphs: SlideParagraph[], slide: number, sel: { slide: number; anchor: SlideCaret; focus: SlideCaret } | null, rd: SlideReading | null): { p: SlideParagraph; caret: number; range?: [number, number] } | null {
  if (!sel || !rd || sel.slide !== slide) return null;
  const line = rd.lines[sel.focus.line]?.info;
  const p = line && paragraphs.find((q) => q.slide === line.slide && q.paragraph === line.paragraph);
  if (!p || !isEditable(p)) return null;
  const off = (c: SlideCaret) => (rd.lines[c.line]?.info.start ?? 0) + c.index;
  const [a, b] = [off(sel.anchor), off(sel.focus)];
  const all = rd.lines[sel.anchor.line]?.info.paragraph === line.paragraph;
  return { p, caret: b, range: all ? [Math.min(a, b), Math.max(a, b)] : undefined };
}
