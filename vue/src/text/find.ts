/**
 * Finds and copies the text of laid-out lines. The lines hold no characters: `texts` gives those of
 * each piece of a page, from the start of its first line on.
 */
import type { Rect } from "amba-office-render";
import { inOrder, isAsk, lastUpTo, placeOn, ringCheck, sameLine, selectionRects, spotOf, type Answer, type LinkedPages, type TextPlace } from "./lines";
import { findAllText, type FindOptions } from "./quote";

export type PieceTexts = (page: number) => readonly string[] | null | undefined;

/** An inline picture's character in the text: copied and searched text leaves it out. */
const PICTURE = "\uFFFC";

export interface TextFound {
  from: TextPlace;
  to: TextPlace;
  /** Worked out when asked for: a text can have 100,000 matches, and few are ever shown. */
  readonly rects: Rect[];
}

/** So many matches of one page or slide are marked: each is an element of the page, and no page that is read has more. */
export const MARKS_MAX = 2_000;

/** The first of the matches that are marked: the ones around the current one where there are more than `MARKS_MAX`. */
export const firstMarked = (count: number, current: number): number => Math.max(0, Math.min(current - MARKS_MAX / 2, count - MARKS_MAX));

/** Every match on a page with its boxes, piece by piece. One that goes on over the end of a page or a column is not among them. */
export function findOnPage(pages: LinkedPages, texts: PieceTexts, page: number, query: string, o: FindOptions = {}): TextFound[] {
  const own = texts(page);
  return (pages(page)?.pieces ?? []).flatMap((piece, n) => {
    let text = "";
    /** The offset of each UTF-16 unit of `text`. */
    const offsets: number[] = [];
    let at = piece.lines[0]?.start ?? 0;
    for (const c of own?.[n] ?? "") {
      if (c !== PICTURE) {
        text += c;
        for (let k = 0; k < c.length; k++) offsets.push(at);
      }
      at++;
    }
    const place = (offset: number, end: boolean): TextPlace | null => {
      const line = lastUpTo(piece.lines.length, (i) => piece.lines[i].start, end ? offset - 1 : offset);
      const s = spotOf(pages, { page, piece: n, line });
      if (isAsk(s)) return null;
      const i = Math.max(0, lastUpTo(s.last + 1, (k) => s.line.offsets[k], offset));
      // Inside a character of several parts: all of it.
      return placeOn(s, end && s.line.offsets[i] < offset ? Math.min(i + 1, s.last) : i);
    };
    return findAllText(text, query, o).flatMap(([a, b]) => {
      const [from, to] = [place(offsets[a], false), place(offsets[b - 1] + 1, true)];
      if (!from || !to) return [];
      let known: Rect[] | undefined;
      return [{
        from,
        to,
        get rects() {
          if (known) return known;
          const rects = selectionRects(pages, piece.story, from, to, page);
          return (known = isAsk(rects) ? [] : rects);
        },
      }];
    });
  });
}

/** The characters between two places of one text, by the links from line to line. */
export function textBetween(pages: LinkedPages, texts: PieceTexts, a: TextPlace, b: TextPlace): Answer<{ text: string }> {
  const [from, to] = inOrder(a, b);
  const round = ringCheck();
  let text = "";
  for (let s = spotOf(pages, from); ; ) {
    if (isAsk(s)) return s;
    if (round(s, pages)) return { ask: "step" };
    const { at, piece, line, links } = s;
    const own = texts(at.page);
    if (!own) return { ask: "page", page: at.page };
    const last = sameLine(at, to);
    const base = piece.lines[0].start;
    const chars = [...(own[at.piece] ?? "")].slice((sameLine(at, from) ? from.offset : line.start) - base, (last ? to.offset : line.end) - base);
    text += chars.filter((c) => c !== PICTURE).join("");
    if (last) return { text };
    if (links.breaks) text += "\n";
    if (!links.next) return { ask: "step" };
    s = spotOf(pages, links.next);
  }
}
