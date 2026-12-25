/**
 * A typed word that runs past the end of its line goes to the start of the next one at once, where that is certain:
 * the line has its places from the layout, only what was typed since is measured. The words that this pushes out of
 * the lines below go on in the same way. It is drawn until the layout answers, whose lines take its place in any case.
 */
import type { DocxFragmentInfo } from "./types";
import type { Measure } from "./pageText";
import { copyOf, lay, movedRow, NEXT_PARAGRAPH, spaceWidth, type Letter, type Row, type TypedRows } from "./typedRows";

/** How far the measured letters may be off, points: closer to the margin a line stays as it is. The scenario `w-type-widths` checks it. */
export const SURE = 1;
/** Letters a line is never broken between; a hyphen or a slash is not one. */
const WORD = /^[\p{Script=Latin}\p{Script=Greek}\p{Script=Cyrillic}\p{M}\p{Nd}.,;:!?"'’”)…]+$/u;

export interface WrapIn {
  /** The rows without what was typed since. */
  base: TypedRows;
  caret: number;
  /** The width of the box the rows stand in. */
  width: number;
  align?: DocxFragmentInfo["align"];
  /** Where the lines behind a paragraph's first one start in it, when that has a hanging indent; null: it has none.
   * Undefined: not known. */
  indent?: number | null;
  measure: Measure;
}

const ends = (l: Letter) => l.ch === " " || l.ch === NEXT_PARAGRAPH;
const lengthOf = (letters: Letter[]) => letters.reduce((n, l) => n + l.n, 0);

/** `typed` with the word at the caret on the next line, and the height of a line that is new; null: it stays as it is. */
export function wrapTyped(typed: TypedRows, { base, caret, width, align, indent, measure }: WrapIn): { rows: TypedRows; grown: number } | null {
  const at = typed.rows.findIndex((r, k) => r !== base.rows[k]);
  if (at < 0 || (align && align !== "justify")) return null;
  const natural = (l: Letter) => (align && l.ch === " " ? spaceWidth(l, measure) : l.w);
  /** The first letter of the first word past the margin; null: there is none, or it is not certain. `known`: as many letters stand as the layout has them. */
  function breakOf({ letters, seen, left, cut }: Row, known: number): number | null {
    if (cut || letters.some((l, i) => l !== seen[i] || !(ends(l) || WORD.test(l.ch)))) return null;
    let [x, word] = [left, 0];
    for (let i = 0; i < letters.length; i++) {
      x += natural(letters[i]);
      if (ends(letters[i])) word = i + 1;
      else if (i + 1 === letters.length || ends(letters[i + 1])) {
        if (x > width + SURE) return word || null;
        if (i >= known && !(x <= width - SURE)) return null;
      }
    }
    return null;
  }
  const rows = [...typed.rows];
  const changed = rows[at].letters.findIndex((l, i) => l.ch !== base.rows[at]?.letters[i]?.ch);
  const known = changed < 0 ? rows[at].letters.length : changed;
  /** What was moved so far. */
  const done = (k: number) => (k === at ? null : { rows: { ...typed, rows }, grown: 0 });
  for (let k = at; ; k++) {
    const row = rows[k];
    const word = breakOf(row, k === at ? known : 0);
    const from = row.from + lengthOf(row.letters.slice(0, word ?? 0));
    if (word === null || (k === at && caret < from)) return done(k);
    const own = copyOf(row);
    const moved = own.letters.splice(word).map((l) => ({ ...l, w: natural(l) }));
    own.seen = [...own.letters];
    const upper = { ...own, wraps: true };
    const next = rows[k + 1];
    if (row.wraps) {
      // The rest of the paragraph is on another page, or stands there in another order.
      if (next?.from !== row.from + lengthOf(row.letters) || next.home !== row.home || next.letters.some((l, i) => l !== next.seen[i])) return done(k);
      const lower = copyOf(next);
      lower.seen = lower.letters = [...moved, ...lower.letters];
      lay(Object.assign(lower, { from }));
      rows.splice(k, 2, upper, lower);
      continue;
    }
    // A line that is new. Where it starts tells the one above, if that is not the paragraph's first. A first one at the
    // edge of the box has no indent of its own.
    const plain = indent === null && !row.label.length && Math.abs(row.left) < 0.01 ? row.left : undefined;
    const left = rows[k - 1]?.wraps ? row.left : (indent ?? plain);
    if (left === undefined) return done(k);
    const grown = row.bottom - row.top;
    const lower = { ...movedRow(own, left - own.left, grown), from, left, letters: moved, seen: moved, label: [] };
    lay(lower);
    rows.splice(k, 1, upper, lower);
    return { rows: { ...typed, rows: rows.map((r, i) => (i > k + 1 ? movedRow(r, 0, grown) : r)) }, grown };
  }
}
