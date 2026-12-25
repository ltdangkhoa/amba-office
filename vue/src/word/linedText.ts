/**
 * A page's text as the page view reads it (`PageText`), taken from the lines Rust sent: no place is
 * worked out here. Its carets are the places of those lines: `line` counts the lines of the page piece
 * by piece, `index` the places of the line. A page with typed text has the lines drawn over it instead
 * (`typedPage`).
 */
import type { LineStyle } from "amba-office-render";
import type { WordAnswerPlace, WordArea, WordPlaceRef } from "./port";
import type { DocxFragmentInfo } from "./types";
import type { Caret, PageText, TextChar, TextLine } from "./pageText";
import { isAsk, placeOn, spotOf, type LinkedPage, type LinkedPages, type TextPlace } from "./textLines";

/** Where a line stands in the lines Rust sent. */
export interface LineAt {
  frag: DocxFragmentInfo;
  piece: number;
  line: number;
  offsets: ArrayLike<number>;
  xs: ArrayLike<number>;
}

/** Small capitals have their smaller size in the font. */
const capitals = (s: LineStyle | undefined) => (s?.caps || s?.small_caps ? { caps: true } : {});

const cache = new WeakMap<DocxFragmentInfo[], { page: LinkedPage; band: boolean; text: PageText }>();

/** `frags`: all of the page, in the order of its pieces; `band`: headers and footers are edited. */
export function linedText(page: LinkedPage, frags: DocxFragmentInfo[], band: boolean): PageText {
  const hit = cache.get(frags);
  if (hit?.page === page && hit.band === band) return hit.text;
  const lines: TextLine[] = [];
  const first: number[] = [];
  page.pieces.forEach((piece, n) => {
    first.push(lines.length);
    const frag = frags[n];
    if (!frag || frag.paragraph !== piece.paragraph) return;
    const text = Array.from(frag.text);
    piece.lines.forEach((l, line) => {
      const { leftToRight } = piece.links[line];
      const look = (offset: number) => page.styles[(l.styles.find((s) => offset < s.end) ?? l.styles[l.styles.length - 1])?.style ?? -1];
      const chars: TextChar[] = [];
      for (let i = 0; i + 1 < l.offsets.length; i++) {
        const style = look(l.offsets[i]);
        chars.push({ ch: text.slice(l.offsets[i] - frag.start, l.offsets[i + 1] - frag.start).join(""), x0: l.xs[i], x1: l.xs[i + 1], font: style?.font, color: style?.color, ...capitals(style) });
      }
      leftToRight?.letters.forEach((letter, k) => {
        chars[letter].x0 = l.xs[leftToRight.edges[k]];
        chars[letter].x1 = l.xs[leftToRight.edges[k + 1]];
      });
      const own = look(l.start);
      lines.push({
        baseline: l.baseline,
        top: l.baseline - l.ascent,
        bottom: l.baseline + l.descent,
        chars,
        text: chars.map((c) => c.ch).join(""),
        font: own?.font,
        color: own?.color,
        ...capitals(own),
        box: { x0: piece.rect.x, x1: piece.rect.x + piece.rect.w },
        label: l.label ? { text: l.label.text.trimEnd(), x0: l.label.x0, x1: l.label.x1 } : undefined,
        laid: { frag, piece: n, line, offsets: l.offsets, xs: l.xs },
      });
    });
  });
  const text: PageText = { lines, lined: { page, band, first } };
  cache.set(frags, { page, band, text });
  return text;
}

type TextOf = (page: number) => PageText | null;

/** The lines of the pages that have them. */
export const linkedPages =
  (textOf: TextOf): LinkedPages =>
  (page) =>
    textOf(page)?.lined?.page ?? null;

/** The place in the lines of caret `c` of `page`; null when it is not on one of them. */
export function placeOfCaret(textOf: TextOf, page: number, c: Caret): TextPlace | null {
  const at = textOf(page)?.lines[c.line]?.laid;
  const s = at && spotOf(linkedPages(textOf), { page, piece: at.piece, line: at.line });
  return s && !isAsk(s) ? placeOn(s, Math.max(0, Math.min(c.index, s.last))) : null;
}

/** The caret at a place of `pt`. */
export const caretOfPlace = (pt: PageText, p: Pick<TextPlace, "piece" | "line" | "index">): Caret => ({ line: (pt.lined?.first[p.piece] ?? 0) + p.line, index: p.index });

/** A place as a question to the layout names it. */
export const placeRef = ({ paragraph, offset, side, page }: TextPlace): WordPlaceRef => ({ paragraph, offset, side, page });
export const areaOf = (band: boolean): WordArea => (band ? "headersAndFooters" : "text");

/** The caret at a place the layout answered; null when the page's lines do not have it, undefined while it is not read. */
export function answeredCaret(textOf: TextOf, p: WordAnswerPlace): (Caret & { page: number }) | null | undefined {
  const pt = textOf(p.page);
  if (!pt?.lined) return undefined;
  const line = pt.lined.page.pieces[p.piece]?.lines[p.line];
  return line && p.index < line.offsets.length ? { page: p.page, ...caretOfPlace(pt, p) } : null;
}
