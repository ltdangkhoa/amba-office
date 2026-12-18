/**
 * Autoscroll while dragging past the grid's edge (the fill handle, a selection drag), as pure
 * math: the host keeps the timer and the DOM. While a drag is on, the host calls
 * `autoScrollStep` every `AUTOSCROLL_TICK_MS` with the pointer's last view point; when the step
 * is not zero it scrolls the view by it (clamped to the content) and replays the last pointer
 * move, so the outline or the selection follows the newly shown cells. The speed grows with the
 * distance past the edge, as in Excel: a pointer just past the edge creeps, one far past it
 * races.
 *
 * Edges are the scrollable cells area in view pixels: below the column header and the frozen
 * rows, right of the row header and the frozen columns (`scrollEdges`). A pointer over the
 * headers or the frozen panes is past the top or left edge, so it scrolls back.
 */

/** The host's timer period while a drag may autoscroll. */
export const AUTOSCROLL_TICK_MS = 30;
/** Pixels per tick right past the edge. */
export const AUTOSCROLL_MIN_PX = 6;
/** Pixels per tick at most (a pointer far past the edge). */
export const AUTOSCROLL_MAX_PX = 400;

/** The scrollable cells area in view pixels. */
export interface ScrollEdges {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** The geometry `scrollEdges` reads (a `SheetGeometry` fits). */
export interface ScrollEdgeGeometry {
  readonly headerW: number;
  readonly headerH: number;
  readonly frozenRows?: number;
  readonly frozenCols?: number;
  /** The frozen panes' size in pixels, when the geometry knows it (wins over the counts). */
  readonly frozenW?: number;
  readonly frozenH?: number;
  readonly rows: { offset(i: number): number };
  readonly cols: { offset(i: number): number };
}

/** The scrollable cells area of `geo` in a view of `width` × `height` pixels. */
export function scrollEdges(geo: ScrollEdgeGeometry, view: { width: number; height: number }): ScrollEdges {
  const left = geo.headerW + (geo.frozenW ?? (geo.frozenCols ? geo.cols.offset(geo.frozenCols) : 0));
  const top = geo.headerH + (geo.frozenH ?? (geo.frozenRows ? geo.rows.offset(geo.frozenRows) : 0));
  return { left, top, right: Math.max(left, view.width), bottom: Math.max(top, view.height) };
}

/**
 * Pixels per tick for a pointer `distance` pixels past an edge: 0 inside, then
 * `AUTOSCROLL_MIN_PX + d + d²/40`, at most `AUTOSCROLL_MAX_PX` (rounded). Growing faster than
 * the distance, as Excel speeds up the further out the pointer goes.
 */
export function autoScrollSpeed(distance: number): number {
  if (!(distance > 0)) return 0;
  return Math.round(Math.min(AUTOSCROLL_MAX_PX, AUTOSCROLL_MIN_PX + distance + (distance * distance) / 40));
}

/**
 * The scroll for one tick with the pointer at view point (`x`, `y`): negative to scroll left or
 * up, positive to scroll right or down, 0 on an axis where the pointer is inside the area.
 */
export function autoScrollStep(x: number, y: number, edges: ScrollEdges): { dx: number; dy: number } {
  const past = (v: number, lo: number, hi: number) => (v < lo ? -autoScrollSpeed(lo - v) : v > hi ? autoScrollSpeed(v - hi) : 0);
  return { dx: past(x, edges.left, edges.right), dy: past(y, edges.top, edges.bottom) };
}

/**
 * The step clamped to what can still scroll: `view`'s scroll position against the content's
 * size (`maxLeft`/`maxTop`, the largest scroll positions). Zero on an axis already at its end,
 * so the host can stop its timer when both are zero.
 */
export function clampScroll(step: { dx: number; dy: number }, view: { scrollLeft: number; scrollTop: number }, maxLeft: number, maxTop: number): { dx: number; dy: number } {
  const clamp = (d: number, at: number, max: number) => Math.max(-at, Math.min(Math.max(0, max - at), d)) || 0;
  return { dx: clamp(step.dx, view.scrollLeft, maxLeft), dy: clamp(step.dy, view.scrollTop, maxTop) };
}
