/**
 * The grid's zoom arithmetic, pure so it is testable without a DOM. The grid
 * keeps geometry, hit-testing and overlays in view pixels (zoom 100 %); the scroller and the
 * pointer work in screen pixels. `clientToView` and `viewToClient` are the only two places
 * that convert, so a click, a menu anchor and an overlay agree at every zoom level.
 */
/** The zoom presets of the status bar (percent). */
/** The format bar's zoom list (Google Sheets' presets). */
export const ZOOM_PRESETS = [50, 75, 90, 100, 125, 150, 200] as const;
/** What ⌘+ / ⌘− step through (the presets, plus Excel's 10 % steps below 50). */
const STEPS = [10, 25, 50, 75, 100, 125, 150, 200, 300, 400];
export const MIN_ZOOM_PCT = 10;
export const MAX_ZOOM_PCT = 400;

/** A zoom in percent, kept whole and inside Excel's range (10–400). */
export function clampPct(pct: number): number {
  if (!Number.isFinite(pct) || pct <= 0) return 100;
  return Math.min(MAX_ZOOM_PCT, Math.max(MIN_ZOOM_PCT, Math.round(pct)));
}

/** The next preset above (`dir` 1) or below (-1) `pct`; stays at the end of the range. */
export function stepPct(pct: number, dir: 1 | -1): number {
  const cur = clampPct(pct);
  if (dir > 0) return STEPS.find((s) => s > cur) ?? MAX_ZOOM_PCT;
  return [...STEPS].reverse().find((s) => s < cur) ?? MIN_ZOOM_PCT;
}

/** Zoom change per pixel of Ctrl/⌘ + wheel or pinch: e^(−0.01·deltaY), as browsers pinch-zoom. */
export const WHEEL_ZOOM_RATE = 0.01;
/** One event moves at most this many pixels' worth (a mouse notch is ~±1.28×, not a jump). */
const WHEEL_ZOOM_MAX_DELTA = 25;

/**
 * The zoom (1 = 100 %) after a Ctrl/⌘ + wheel or trackpad pinch of `deltaY` pixels: scrolling
 * up zooms in. The change is multiplicative, so the same pinch scales 50 % and 300 % alike, and
 * the zoom is not rounded: a pinch's many tiny deltas add up smoothly instead of each one being
 * forced to a whole percent.
 */
export function wheelZoom(zoom: number, deltaY: number): number {
  const z = Number.isFinite(zoom) && zoom > 0 ? zoom : 1;
  const dy = Math.max(-WHEEL_ZOOM_MAX_DELTA, Math.min(WHEEL_ZOOM_MAX_DELTA, deltaY));
  return Math.min(MAX_ZOOM_PCT / 100, Math.max(MIN_ZOOM_PCT / 100, z * Math.exp(-dy * WHEEL_ZOOM_RATE)));
}

/** Screen pixels inside the scroller (`x`, `y` from its content origin) to view pixels. */
export function clientToView(client: { x: number; y: number }, origin: { x: number; y: number }, zoom: number): { x: number; y: number } {
  return { x: (client.x - origin.x) / zoom, y: (client.y - origin.y) / zoom };
}

/** View pixels to client coordinates; the inverse of `clientToView`. */
export function viewToClient(view: { x: number; y: number }, origin: { x: number; y: number }, zoom: number): { x: number; y: number } {
  return { x: origin.x + view.x * zoom, y: origin.y + view.y * zoom };
}

/**
 * The scroll (view pixels, one axis) that keeps the sheet point under the pointer where it is
 * when the zoom goes from `zoom` to `nextZoom` (Ctrl/⌘ + wheel). `cursor` is the pointer's
 * screen-pixel position inside the scroller; `frozenEdge` is where the scrolling pane starts in
 * view pixels (the header plus the frozen rows or columns, the header alone when nothing is
 * frozen).
 *
 * The view pixel under the pointer is `cursor / zoom`; the sheet point there is
 * `scroll + cursor / zoom` (the headers and frozen panes do not scroll, they shift both sides
 * by the same amount). Keeping it fixed gives `scroll + cursor / zoom - cursor / nextZoom`.
 * Over a frozen area or a header there is no scrolling sheet point to hold, so the pane's edge
 * is the anchor: its first cell stays at the edge, which leaves the scroll as it is. When
 * zooming in widens the frozen area past the pointer, the point goes to the pane edge instead of
 * hiding behind it. Never below 0 (the browser clamps the upper end to the content).
 */
export function anchoredScroll(scroll: number, cursor: number, zoom: number, nextZoom: number, frozenEdge: number): number {
  if (!(zoom > 0) || !(nextZoom > 0)) return Math.max(0, scroll);
  if (cursor < frozenEdge * zoom) return Math.max(0, scroll);
  const to = Math.max(cursor, frozenEdge * nextZoom);
  return Math.max(0, scroll + cursor / zoom - to / nextZoom);
}
