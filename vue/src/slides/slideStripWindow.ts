/**
 * The thumbnail strip's virtual window: every thumbnail has the same height, so the
 * ones in view follow from the scroll position alone. Only those and a few either side
 * (overscan) are in the page; the list keeps its full height so the scroll bar and
 * "scroll to slide N" do not change. Pure functions, tested without a DOM.
 */

/** Space between two thumbnails, CSS px (the strip's own gap). */
export const THUMB_GAP = 10;
/** Thumbnails kept in the page above and below the ones in view. */
export const OVERSCAN = 4;
/** The viewport height assumed before the strip has been measured. */
export const FALLBACK_VIEWPORT = 900;

export interface WindowInput {
  scrollTop: number;
  /** Height of the strip's visible part. */
  viewport: number;
  /** Distance from the top of the scroll content to the first thumbnail. */
  offset: number;
  /** Height of one thumbnail plus the gap. */
  stride: number;
  count: number;
  overscan?: number;
}

/** The slides to render, `start` inclusive, `end` exclusive; the first and last visible one too. */
export interface StripWindow {
  start: number;
  end: number;
  firstVisible: number;
  lastVisible: number;
}

export function stripWindow(i: WindowInput): StripWindow {
  const n = Math.max(0, Math.floor(i.count));
  if (n === 0 || !(i.stride > 0)) return { start: 0, end: 0, firstVisible: 0, lastVisible: -1 };
  const over = i.overscan ?? OVERSCAN;
  const view = i.viewport > 0 ? i.viewport : FALLBACK_VIEWPORT;
  const top = Math.max(0, i.scrollTop - i.offset);
  const first = Math.min(n - 1, Math.floor(top / i.stride));
  const last = Math.max(first, Math.min(n - 1, Math.ceil((top + view) / i.stride) - 1));
  return { start: Math.max(0, first - over), end: Math.min(n, last + 1 + over), firstVisible: first, lastVisible: last };
}

/** The list's height: every thumbnail and the gaps between them. */
export function listHeight(count: number, itemH: number): number {
  return count > 0 ? count * (itemH + THUMB_GAP) - THUMB_GAP : 0;
}

/** Where thumbnail `index` sits in the list. */
export const slideTop = (index: number, itemH: number) => index * (itemH + THUMB_GAP);

/**
 * The scroll position that shows thumbnail `index` fully, or null when it already is (`pad`
 * px of margin kept around it).
 */
export function revealScroll(o: { index: number; scrollTop: number; viewport: number; offset: number; itemH: number; pad?: number }): number | null {
  const pad = o.pad ?? 8;
  const view = o.viewport > 0 ? o.viewport : FALLBACK_VIEWPORT;
  const top = o.offset + slideTop(o.index, o.itemH);
  const bottom = top + o.itemH;
  if (top - pad < o.scrollTop) return Math.max(0, top - pad);
  if (bottom + pad > o.scrollTop + view) return Math.max(0, bottom + pad - view);
  return null;
}

/** The slides to fetch for a window, nearest to its middle first (what is in view comes before the overscan). */
export function fetchOrder(w: StripWindow): number[] {
  const out: number[] = [];
  for (let i = w.start; i < w.end; i++) out.push(i);
  const mid = (w.firstVisible + w.lastVisible) / 2;
  return out.sort((a, b) => Math.abs(a - mid) - Math.abs(b - mid) || a - b);
}
