/**
 * The canvas grid owns the wheel, as Google Sheets does. On WebKit's async
 * scrolling path the scroller moves on the scrolling thread while the sticky canvas repaints on
 * the main thread, so the cells trail the scrollbar by a frame or two. The grid takes the wheel
 * instead (a non-passive listener), adds its deltas here, and moves the scroller inside its own
 * paint, so the scroller and the painted cells always show the same position.
 *
 * Pure helpers: delta normalisation (pixel deltas from a trackpad, line deltas from a mouse,
 * shift+wheel), the pending-delta accumulator, and the check that
 * leaves the wheel to a scrollable element inside the grid (a filter list, a long editor).
 */

export interface WheelLike {
  deltaX: number;
  deltaY: number;
  /** 0 pixels, 1 lines, 2 pages (WheelEvent.DOM_DELTA_*). */
  deltaMode: number;
  shiftKey: boolean;
}

export interface Delta {
  dx: number;
  dy: number;
}

/** A wheel event in screen pixels: lines are `linePx` (one row, as Excel scrolls), pages the visible box. */
export function normalizeWheel(e: WheelLike, linePx: number, page: { width: number; height: number }): Delta {
  let dx = e.deltaX;
  let dy = e.deltaY;
  if (e.deltaMode === 1) {
    dx *= linePx;
    dy *= linePx;
  } else if (e.deltaMode === 2) {
    dx *= page.width;
    dy *= page.height;
  }
  // A mouse wheel with shift scrolls sideways; macOS already sends it as deltaX.
  if (e.shiftKey && dx === 0) [dx, dy] = [dy, 0];
  return { dx: dx || 0, dy: dy || 0 };
}

export interface ScrollPos {
  left: number;
  top: number;
}

/**
 * Wheel deltas waiting for the next paint. `take` turns them into the scroller's next
 * position, clamped to its range; `carry` keeps the sub-pixel part the scroller rounded away,
 * so slow trackpad motion is not lost.
 */
export class ScrollAccumulator {
  private dx = 0;
  private dy = 0;

  add(d: Delta) {
    this.dx += d.dx;
    this.dy += d.dy;
  }

  get pending(): boolean {
    return this.dx !== 0 || this.dy !== 0;
  }

  clear() {
    this.dx = 0;
    this.dy = 0;
  }

  take(cur: ScrollPos, max: ScrollPos): ScrollPos | null {
    if (!this.pending) return null;
    const next = { left: clamp(cur.left + this.dx, 0, Math.max(0, max.left)), top: clamp(cur.top + this.dy, 0, Math.max(0, max.top)) };
    this.clear();
    return next;
  }

  /** After the scroller took `target` and reports `actual`: keeps the rounding left inside the range. */
  carry(target: ScrollPos, actual: ScrollPos, max: ScrollPos) {
    const rest = (t: number, a: number, m: number) => (t > 0 && t < m && Math.abs(t - a) < 1 ? t - a : 0);
    this.dx += rest(target.left, actual.left, max.left);
    this.dy += rest(target.top, actual.top, max.top);
  }
}

const clamp = (x: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, x));

const SCROLLS = /^(auto|scroll|overlay)$/;

/**
 * True when an element between `target` and the grid's scroller (exclusive) can still scroll
 * in the wheel's direction: that element keeps the wheel (a popover list, a tall editor).
 */
export function innerScrollTakes(target: EventTarget | null, root: Element, d: Delta): boolean {
  let el = target instanceof Element ? target : null;
  while (el && el !== root) {
    if (el instanceof HTMLElement) {
      const st = getComputedStyle(el);
      if (d.dy !== 0 && SCROLLS.test(st.overflowY) && el.scrollHeight > el.clientHeight) {
        if (d.dy < 0 ? el.scrollTop > 0 : el.scrollTop + el.clientHeight < el.scrollHeight - 0.5) return true;
      }
      if (d.dx !== 0 && SCROLLS.test(st.overflowX) && el.scrollWidth > el.clientWidth) {
        if (d.dx < 0 ? el.scrollLeft > 0 : el.scrollLeft + el.clientWidth < el.scrollWidth - 0.5) return true;
      }
    }
    el = el.parentElement;
  }
  return false;
}
