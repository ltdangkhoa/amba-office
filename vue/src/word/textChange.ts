/**
 * What a typed text changes, for writing it, for undo and for the places that go with it, and whether two parts
 * of paragraphs stand in one table cell.
 */
import type { DocxFragmentInfo } from "./types";

/** Where `text` differs from `layout` (code points): `[from, to)` of `text` replaces
 * `[from, oldTo)` of `layout`. An insertion that may also end at `caret` is placed there (the
 * engine places it the same way, `text_diff_at`). */
export function changedSpan(layout: string, text: string, caret: number): { from: number; to: number; oldTo: number } {
  const a = Array.from(layout);
  const b = Array.from(text);
  let p = 0;
  while (p < a.length && p < b.length && a[p] === b[p]) p++;
  let s = 0;
  while (s < a.length - p && s < b.length - p && a[a.length - 1 - s] === b[b.length - 1 - s]) s++;
  const ins = b.length - a.length;
  if (ins > 0 && a.length - s === p) {
    const q = caret - ins;
    const fits = q >= 0 && q <= a.length && a.slice(0, q).join("") === b.slice(0, q).join("") && a.slice(q).join("") === b.slice(q + ins).join("");
    if (fits) return { from: q, to: q + ins, oldTo: q };
  }
  return { from: p, to: b.length - s, oldTo: a.length - s };
}

/** Whether the caret puts typed text elsewhere than the diff alone does (the write then sends it). */
export function caretPlaces(layout: string, text: string, caret: number): boolean {
  return changedSpan(layout, text, caret).from !== changedSpan(layout, text, -1).from;
}

/** The table cell a part of a paragraph is in; empty outside tables. */
export const cellKey = (f: DocxFragmentInfo) => (f.cell ? `${Math.round(f.cell.x)},${Math.round(f.cell.y)}` : "");
