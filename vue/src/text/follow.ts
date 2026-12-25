/**
 * Where a key takes the caret, by the links and marks the layout wrote onto the lines. A target on a
 * page that is not loaded is an {@link Ask} for that page, never the next one that is.
 */
import { isAsk, lastUpTo, letterUnder, lineUnder, MARK, nearest, placeOn, ringCheck, spotOf, type Answer, type LinkedPages, type Spot, type TextPlace } from "./lines";

export type Dir = "back" | "forward";
type Pos = [spot: Spot, index: number];

const has = ([s, i]: Pos, bit: number) => !!(s.links.marks[i] & bit);

/** The place one character on; null at the end of the text. `round`: that of the whole walk. */
function beside(pages: LinkedPages, [s, i]: Pos, dir: Dir, round: ReturnType<typeof ringCheck>): Answer<Pos> | null {
  const on = dir === "forward";
  const { next, previous, joinsNext, joinsPrevious } = s.links;
  const [link, joined] = on ? [next, joinsNext] : [previous, joinsPrevious];
  // The end of a line and the start of the one it is joined to are one offset: one key passes both.
  if (on ? i < s.last && !(joined && i + 1 === s.last) : i > 0) return [s, on ? i + 1 : i - 1];
  if (!link) return null;
  const to = spotOf(pages, link);
  if (isAsk(to)) return to;
  if (round(to, pages)) return { ask: "step" };
  const there: Pos = [to, on ? 0 : to.last];
  return joined && (!on || i === s.last) ? beside(pages, there, dir, round) : there;
}

/** Goes on from place to place until `stop`; at the end of the text it is the last place there. */
function walk(pages: LinkedPages, from: TextPlace, dir: Dir, stop: (p: Pos) => boolean): Answer<TextPlace> {
  const s = spotOf(pages, from);
  if (isAsk(s)) return s;
  const round = ringCheck();
  for (let at: Pos = [s, from.index]; ; ) {
    const to = beside(pages, at, dir, round);
    if (!to) return placeOn(...at);
    if (isAsk(to)) return to;
    if (stop(to)) return placeOn(...to);
    at = to;
  }
}

/** Left and right. Text whose places are not known is one step. */
export const stepChar = (pages: LinkedPages, from: TextPlace, dir: Dir) => walk(pages, from, dir, () => true);

/** Ctrl or Option with left and right. */
export const stepWord = (pages: LinkedPages, from: TextPlace, dir: Dir) => walk(pages, from, dir, (p) => has(p, dir === "forward" ? MARK.wordRight : MARK.wordLeft));

/** Home and End. The end of a line that wraps stays on it. */
export function lineEdge(pages: LinkedPages, from: TextPlace, dir: Dir): Answer<TextPlace> {
  const s = spotOf(pages, from);
  return isAsk(s) ? s : placeOn(s, dir === "forward" ? s.last : 0);
}

/**
 * Up and down, to the place nearest to `goalX`: the caret's x before the first of several such steps,
 * which the caller keeps, so that a short line does not lose the column. `band`: headers and footers
 * are edited.
 */
export function stepLine(pages: LinkedPages, from: TextPlace, dir: Dir, goalX: number, band = false): Answer<TextPlace> {
  const s = spotOf(pages, from);
  if (isAsk(s)) return s;
  // The links hold while the text the line belongs to is edited.
  if (s.piece.band !== band) return { ask: "step" };
  const targets = dir === "forward" ? s.links.down : s.links.up;
  if (!targets.length) return lineEdge(pages, from, dir);
  const to = spotOf(pages, targets[Math.max(0, lastUpTo(targets.length, (i) => targets[i].from, Math.fround(goalX)))]);
  if (isAsk(to)) return to;
  const i = nearest(to, goalX);
  return i === null ? { ask: "step" } : placeOn(to, i);
}

/** The word under a point with the space after it, as a double click takes it; null on a page without such text. */
export function wordUnder(pages: LinkedPages, page: number, x: number, y: number, band = false): Answer<{ from: TextPlace; to: TextPlace }> | null {
  const s = lineUnder(pages, page, x, y, band);
  if (!s || isAsk(s)) return s;
  if (!s.last) return { from: placeOn(s, 0), to: placeOn(s, 0) };
  const i = letterUnder(s, x);
  let from: Pos = [s, i];
  let round = ringCheck();
  while (!has(from, MARK.edge) && (from[1] || from[0].links.joinsPrevious)) {
    if (has(from, MARK.unknown)) return { ask: "step" };
    const back = beside(pages, from, "back", round);
    if (!back) break;
    if (isAsk(back)) return back;
    from = back;
  }
  if (has(from, MARK.unknown) || has([s, i], MARK.unknown)) return { ask: "step" };
  let to: Pos = [s, i + 1];
  round = ringCheck();
  while (!has(to, MARK.edge)) {
    if (to[1] === to[0].last) {
      const { next, joinsNext } = to[0].links;
      if (!next || !joinsNext) break;
      const line = spotOf(pages, next);
      if (isAsk(line)) return line;
      if (round(line, pages)) return { ask: "step" };
      // The same offset: the word ends on the upper line.
      if (has([line, 0], MARK.edge) || !line.last) break;
      to = [line, 0];
    }
    if (has(to, MARK.unknown)) return { ask: "step" };
    to = [to[0], to[1] + 1];
  }
  if (has(to, MARK.space) && to[1] < to[0].last) to = [to[0], to[1] + 1];
  return { from: placeOn(...from), to: placeOn(...to) };
}
