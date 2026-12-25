/**
 * Whether the pages mark all that a selection's paragraph range holds. The selection goes by the text, and its
 * pages are told so (`pagesOf` in `useWordSelection`); a write goes by paragraph numbers. A range that holds
 * text the user was not shown as selected is not written.
 */
import type { DocxPageLayout } from "./types";
import { paragraphTexts } from "./wordDoc";

export interface At {
  paragraph: number;
  offset: number;
}

/** `a` stands before `b` in the text (negative), at it (0) or behind it. */
export const byText = (a: At, b: At) => a.paragraph - b.paragraph || a.offset - b.offset;

/** Whether the selection, which is `from`..`to` in the text and shown on the pages `marked`, marks all of that, or of
 * its part `part`. */
export function rangeSeen(l: DocxPageLayout, marked: (page: number) => boolean, from: At, to: At, part: [At, At] = [from, to]): boolean {
  if (byText(from, to) > 0) return false;
  const [a, b] = part;
  for (const { paragraph, frags } of paragraphTexts(l).values()) {
    if (paragraph < a.paragraph || paragraph > b.paragraph) continue;
    const lo = paragraph === a.paragraph ? a.offset : 0;
    const hi = paragraph === b.paragraph ? b.offset : Infinity;
    const shown = frags.filter((f) => marked(f.page));
    if (!shown.some((f) => lo !== hi || (f.start <= lo && f.end >= lo))) return false;
    // A header row drawn again on another page is the same text: marked once is enough.
    const missed = frags.some((f) => {
      const [s, e] = [Math.max(f.start, lo), Math.min(f.end, hi)];
      return s < e && !shown.some((g) => g.start <= s && g.end >= e);
    });
    if (missed) return false;
  }
  return true;
}
