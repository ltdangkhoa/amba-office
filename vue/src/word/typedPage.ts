/**
 * A page as the user sees it while a paragraph is typed in: the lines of the page where they were moved
 * (`pageMoves`), and in place of the paragraph's own those drawn over them (`typedDraw`). For the pointer and
 * what is selected: nothing is laid out here.
 */
import type { DocxFragmentInfo, DocxPtRect } from "./types";
import { lineFragment, type Caret, type PageText, type TextLine } from "./pageText";
import type { ReflowStep } from "./pageMoves";
import { NEXT_PARAGRAPH, placesOf, type Row } from "./typedRows";

/** A line drawn for the typed text: per caret index the place in that text and its x, and whether its paragraph goes on after it. */
export interface TypedLine extends TextLine {
  at: number[];
  xs: number[];
  wraps: boolean;
  /** `Row.cut` */
  cut?: boolean;
}

/** What is drawn of the typed text on a page. */
export interface TypedOnPage {
  reflow: ReflowStep[];
  rows: () => TypedLine[];
}

/** The lines of a row in the box `box`: until the layout answers, the text behind an Enter still stands on the row the key was pressed in. */
export function typedLines(row: Row, box: { x: number; w: number }, last: boolean): TypedLine[] {
  const { at, xs, chars } = placesOf(row);
  const out: TypedLine[] = [];
  const add = (a: number, b: number, wraps: boolean) => {
    const own = chars.slice(a, b);
    out.push({ baseline: row.baseline, top: row.baseline - row.ascent, bottom: row.baseline + row.descent, chars: own, text: own.map((c) => c.ch).join(""), box: { x0: box.x, x1: box.x + box.w }, at: at.slice(a, b + 1), xs: xs.slice(a, b + 1), wraps, cut: row.cut });
  };
  let from = 0;
  chars.forEach((c, i) => {
    if (c.ch !== NEXT_PARAGRAPH) return;
    add(from, i, false);
    from = i + 1;
  });
  // A line break has no place behind it.
  const end = chars.length > from && chars[chars.length - 1].ch === "\n" && row.wraps ? chars.length - 1 : chars.length;
  if (!from || from < chars.length || last) add(from, end, row.wraps);
  return out;
}

export interface DrawnPage {
  pt: PageText;
  frags: DocxFragmentInfo[];
  /** Per line of `pt`: its line of the page and how far down it was moved, or the typed line it is. */
  from: Array<{ line: number; dy: number } | TypedLine>;
  /** A line of the page that is of the paragraph typed in; -1 when it has none there. */
  own: number;
}

/** How far down the patch moved what is at the middle of `r`; null: it is no longer on the page. */
function movedBy(steps: ReflowStep[], r: DocxPtRect): number | null {
  const x = r.x + r.w / 2;
  let y = r.y + r.h / 2;
  const start = y;
  for (const s of steps) {
    if (s.kind !== "move" || y < s.y || y >= s.end || x < (s.x0 ?? -Infinity) || x > (s.x1 ?? Infinity)) continue;
    y += s.dy;
    if (y >= s.bottom) return null;
  }
  return y - start;
}

/** The left and the right end of a line's characters. In text from right to left the first one stands at the right,
 * and the first and the last place of the line are its ends. */
export function endsOf({ chars, laid }: TextLine): [number, number] | null {
  if (!chars.length) return null;
  return laid ? [laid.xs[0], laid.xs[laid.xs.length - 1]] : [chars[0].x0, chars[chars.length - 1].x1];
}

const boxOf = (l: TextLine): DocxPtRect => {
  const [x0, x1] = endsOf(l) ?? [l.box?.x0 ?? 0, l.box?.x1 ?? l.box?.x0 ?? 0];
  return { x: x0, y: l.top, w: x1 - x0, h: l.bottom - l.top };
};

/** `text`: what is typed; `own`: the fragments its lines are drawn for, `gone`: the ones it took in. */
export function drawnPage(pt: PageText, frags: DocxFragmentInfo[], text: string, patch: TypedOnPage, own: DocxFragmentInfo[], gone: DocxFragmentInfo[]): DrawnPage {
  const out: DrawnPage = { pt: { lines: [] }, frags: [], from: [], own: -1 };
  const add = (l: TextLine, from: DrawnPage["from"][number]) => (out.pt.lines.push(l), out.from.push(from));
  for (const f of frags) {
    if (own.includes(f) || gone.includes(f)) continue;
    const dy = movedBy(patch.reflow, f.rect);
    if (dy !== null) out.frags.push(dy ? { ...f, rect: { ...f.rect, y: f.rect.y + dy } } : f);
  }
  let typed = own.length ? patch.rows() : [];
  const put = () => {
    const all = Array.from(text);
    let rows: TypedLine[] = [];
    /** Makes a fragment of `rows`: a paragraph, or what this page has of it. */
    const end = () => {
      const [first, last] = [rows[0], rows[rows.length - 1]];
      const [a, b] = [first.at[0], last.at[last.at.length - 1]];
      const from = a ? all.lastIndexOf(NEXT_PARAGRAPH, a - 1) + 1 : 0;
      // Each paragraph typed with Enter is one of its own; they are told by numbers no paragraph has, the same on every page.
      const paragraph = -1 - all.slice(0, from).filter((ch) => ch === NEXT_PARAGRAPH).length;
      const [x0, x1] = [last.box?.x0 ?? 0, last.box?.x1 ?? 0];
      const frag = { ...own[0], paragraph, rect: { x: x0, y: first.top - 0.1, w: x1 - x0, h: last.bottom - first.top + 0.2 }, start: a - from, end: b - from, text: all.slice(a, b).join("") };
      out.frags.push(frag);
      for (const [line, l] of rows.entries()) l.laid = { frag, piece: -1, line, offsets: l.at.map((n) => n - from), xs: l.xs };
      rows = [];
    };
    for (const r of typed) {
      add(r, r);
      rows.push(r);
      if (!r.wraps) end();
    }
    // The paragraph goes on on the next page.
    if (rows.length) end();
    typed = [];
  };
  pt.lines.forEach((l, line) => {
    const f = lineFragment(l, frags);
    if (f && own.includes(f)) {
      out.own = line;
      return put();
    }
    if (f && gone.includes(f)) return;
    const dy = movedBy(patch.reflow, boxOf(l));
    if (dy === null) return;
    add(dy ? { ...l, baseline: l.baseline + dy, top: l.top + dy, bottom: l.bottom + dy } : l, { line, dy });
  });
  put();
  return out;
}

/** The place `offset` of the typed text on a page the user sees; null when it is on another one. */
export function typedCaret(p: DrawnPage, offset: number, upper = false): Caret | null {
  const goesOn = (k: number) => p.from.slice(k + 1).some((l) => "at" in l && l.at[0] === offset);
  const line = p.from.findIndex((l, k) => "at" in l && offset >= l.at[0] && (offset < l.at[l.at.length - 1] || (offset === l.at[l.at.length - 1] && (upper || l.cut || !l.wraps || !goesOn(k)))));
  const l = p.from[line];
  return l && "at" in l ? { line, index: Math.max(0, l.at.findIndex((n) => n >= offset)) } : null;
}
