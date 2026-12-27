/**
 * Which part of each Word page has a canvas. A page that is taller than the window is drawn only
 * where it is seen, with half a window more above and below, in steps of half a window: scrolling
 * draws it again once for each step. While it is scrolled fast, most of that margin is on the side it
 * goes to, for the window may be a frame or two ahead of what is drawn. A smaller page is drawn whole. A page farther away has no pixels.
 *
 * All canvases together have at most `CANVAS_PIXELS` pixels. Only a window so large that twice its
 * height (counted in steps of `ROUND` px) at the pages' width is more than that goes beyond, up to just that.
 */
/** 24 megapixels, about 96 MB. */
export const CANVAS_PIXELS = 24_000_000;
/** The window's height counts in such steps, CSS px: dragging its edge does not draw every page again. */
const ROUND = 200;

/** A strip of a page over its whole width, in device pixels from the page's top. */
export interface PagePart {
  top: number;
  height: number;
}

export interface PartsInput {
  /** The pages that are in the page. */
  pages: readonly number[];
  /** CSS px: where each page starts, and its height. */
  top: (page: number) => number;
  height: (page: number) => number;
  /** Width of the widest page, CSS px. */
  width: number;
  scrollTop: number;
  /** CSS px of the last scroll, down is positive. */
  moving?: number;
  /** Height of the window, CSS px. */
  view: number;
  dpr: number;
}

export const pagePixels = (css: number, dpr: number) => Math.max(1, Math.round(css * dpr));

/** The parts to draw. What did not change since `before` is the same object. */
export function pageParts(i: PartsInput, before?: ReadonlyMap<number, PagePart>): ReadonlyMap<number, PagePart> {
  const window = Math.max(1, Math.ceil(i.view / ROUND)) * ROUND;
  const row = Math.max(1, i.width * i.dpr) * i.dpr;
  /** Drawn beyond the window on each side at least; as much again at most. */
  const margin = Math.max(window / 4, Math.min(window / 2, (CANVAS_PIXELS / row - window) / 4));
  const step = Math.max(1, Math.floor(margin * i.dpr));
  // A step as large as the window is a jump, not a movement.
  const speed = Math.abs(i.moving ?? 0);
  const lead = speed > margin / 4 && speed < window ? Math.sign(i.moving!) * margin * 0.75 : 0;
  const out = new Map<number, PagePart>();
  for (const p of i.pages) {
    const h = i.height(p);
    const full = pagePixels(h, i.dpr);
    const from = i.scrollTop - margin + lead - i.top(p);
    const to = i.scrollTop + i.view + margin + lead - i.top(p);
    let part: PagePart = { top: 0, height: 0 };
    if (to > 0 && from < h) {
      const whole = h <= i.view && (window + 2 * margin + 2 * h) * row <= CANVAS_PIXELS;
      const top = whole ? 0 : Math.min(full - 1, Math.floor((Math.max(0, from) * i.dpr) / step) * step);
      const end = whole ? full : Math.min(full, Math.ceil((to * i.dpr) / step) * step);
      part = { top, height: Math.max(1, end - top) };
    }
    const old = before?.get(p);
    out.set(p, old && old.top === part.top && old.height === part.height ? old : part);
  }
  return before && before.size === out.size && [...out].every(([p, part]) => before.get(p) === part) ? before : out;
}
