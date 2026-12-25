/** Carets ↔ paragraph offsets on a Word page: each line has the offset of every place of its. */
import type { DocxFragmentInfo } from "./types";
import { lineFragment, lineParagraph, type Caret, type PageText } from "./pageText";

/** A line of the paragraph and, per caret index (0..chars.length), its paragraph offset. */
export interface ParaLine {
  line: number;
  at: number[];
}

/** The paragraph's lines on the page, top to bottom, with their offsets (null when it has none). */
export function paragraphLines(pt: PageText | null, frags: DocxFragmentInfo[], paragraph: number): ParaLine[] | null {
  const own = pt?.lines.flatMap((l, line): ParaLine[] => (l.laid?.frag.paragraph === paragraph && lineFragment(l, frags) ? [{ line, at: Array.from(l.laid.offsets) }] : []));
  return own?.length ? own : null;
}

/** The paragraph and code-point offset of a caret (null outside every paragraph fragment). */
export function caretToOffset(pt: PageText | null, c: Caret, frags: DocxFragmentInfo[]): { paragraph: number; offset: number } | null {
  const line = pt?.lines[c.line];
  if (!line) return null;
  const paragraph = lineParagraph(line, frags);
  if (paragraph === null) return null;
  const { offsets } = line.laid!;
  return { paragraph, offset: offsets[Math.max(0, Math.min(c.index, offsets.length - 1))] };
}

/** Why {@link caretToOffset} found no paragraph offset for a caret (dev logs and QA only). */
export function caretFailure(at: object | null, textOf: (page: number) => PageText | null, fragmentsOf: (page: number) => DocxFragmentInfo[]): string {
  // The caller's caret position carries the caret itself (page, line, index) beside its offset.
  const c = at as Partial<Caret & { page: number }> | null;
  if (!c || c.page === undefined || c.line === undefined) return "caret-none";
  const pt = textOf(c.page);
  if (!pt) return "caret-page-not-read";
  const line = pt.lines[c.line];
  if (!line) return "caret-line-missing";
  if (!line.chars.length && !line.box) return "caret-empty-line";
  const frags = fragmentsOf(c.page);
  const paragraph = lineParagraph(line, frags);
  if (paragraph === null) return frags.length ? "caret-outside-fragments" : "caret-no-fragments";
  if (!paragraphLines(pt, frags, paragraph)?.some((l) => l.line === c.line)) return "caret-line-not-in-paragraph";
  return "caret-unmapped";
}

/** The caret before code point `offset` of `paragraph` on the page (null without its lines). Where a line wraps
 * the offset is on two lines: the caret is at the lower one's start, as typing leaves it; `upper`: it stood at
 * the end of the upper one (End, a click past the text). */
export function offsetToCaret(pt: PageText | null, frags: DocxFragmentInfo[], paragraph: number, offset: number, upper = false): Caret | null {
  const lines = paragraphLines(pt, frags, paragraph);
  if (!lines) return null;
  for (const [i, { line, at }] of lines.entries()) {
    const end = at[at.length - 1];
    const next = lines[i + 1];
    if (offset > end || (offset === end && !upper && next && next.at[0] === offset)) continue;
    const index = at.findIndex((n) => n >= offset);
    return { line, index: index < 0 ? at.length - 1 : index };
  }
  const last = lines[lines.length - 1];
  return { line: last.line, index: last.at.length - 1 };
}
