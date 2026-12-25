/** Finds the place of an offset on the loaded pages: for a caret that typing or the layout gives, and after an update. */
import { isAsk, lastUpTo, MARK, placeOn, ringCheck, spotOf, type Answer, type LinkedPages, type Spot, type TextPlace } from "./lines";

/** A place as an edit names it. */
export type TextOffset = Pick<TextPlace, "paragraph" | "offset" | "side" | "page">;

/** A part of a paragraph and the page it is on, as the layout lists them; offsets count as in the lines. */
export interface TextPart {
  page: number;
  start: number;
}

/**
 * The place before the character at `offset`; of the paragraph's end when the text is shorter now.
 * Inside a character of several parts it is the place before that. `side` tells which one where a
 * wrap or a page break gives an offset two. A header is on many pages: the one nearest to `page`.
 *
 * `parts`: those of this paragraph in the layout, which tell the page to load when no loaded one has
 * it. Null: nothing tells it, or the layout has no such text.
 */
export function placeOf(pages: LinkedPages, pageCount: number, { paragraph, offset, side, page: near }: TextOffset, parts: readonly TextPart[] = []): Answer<TextPlace> | null {
  const missing = (page: number) => page >= 0 && page < pageCount && !pages(page);
  let lines: Spot[] = [];
  for (let page = 0; page < pageCount; page++) {
    pages(page)?.pieces.forEach((p, piece) => {
      if (p.paragraph === paragraph) p.lines.forEach((_, line) => lines.push(spotOf(pages, { page, piece, line }) as Spot));
    });
  }
  const nearest = (list: readonly { page: number }[]) => list.reduce((best, { page }) => (Math.abs(page - near) < Math.abs(best - near) ? page : best), list[0].page);
  if (!lines.length) {
    const before = parts.filter((p) => p.start <= offset);
    const start = Math.max(...before.map((p) => p.start));
    const page = parts.length ? nearest(before.length ? before.filter((p) => p.start === start) : parts) : near;
    return missing(page) ? { ask: "page", page } : null;
  }
  if (lines.some((s) => !s.piece.repeated)) lines = lines.filter((s) => !s.piece.repeated);
  else {
    // Rows drawn again: the row itself is on a page before them, which the parts tell or going back page by page finds.
    const page = parts.length ? Math.min(...parts.map((p) => p.page)) : Math.min(...lines.map((s) => s.at.page)) - 1;
    if (missing(page)) return { ask: "page", page };
  }
  // Drawn whole on each page that has it: the same text on another page is not where the caret was.
  if (lines.some(({ piece }) => piece.repeated || piece.wholeOnPage)) {
    if (missing(near)) return { ask: "page", page: near };
    const page = nearest(lines.map((s) => s.at));
    lines = lines.filter((s) => s.at.page === page);
  }
  lines.sort((a, b) => a.line.start - b.line.start || a.at.page - b.at.page || a.at.piece - b.at.piece || a.at.line - b.at.line);
  let s = lines.filter((l) => l.line.offsets[0] <= offset).pop();
  if (!s) {
    const { previous } = lines[0].links;
    return previous && missing(previous.page) ? { ask: "page", page: previous.page } : placeOn(lines[0], 0);
  }
  let i = lastUpTo(s.last + 1, (k) => s!.line.offsets[k], offset);
  const { next } = s.links;
  // The end of a line that goes on is one of two places, and this may be the one that is meant.
  const isEnd = side === "before" && i === s.last && s.line.offsets[i] === offset && placeOn(s, i).side === "before";
  if (offset >= s.line.end && s.line.ending !== "end" && !isEnd && next && missing(next.page)) return { ask: "page", page: next.page };
  if (s.line.offsets[i] < offset && s.links.marks[i] & MARK.unknown) return { ask: "step" };
  const round = ringCheck();
  while (side === "before" && i === 0 && s.links.previous) {
    const up = spotOf(pages, s.links.previous);
    if (isAsk(up)) return up;
    if (round(up, pages)) return { ask: "step" };
    if (up.piece.paragraph !== paragraph || up.line.offsets[up.last] !== s.line.offsets[0]) break;
    [s, i] = [up, up.last];
  }
  return placeOn(s, i);
}
