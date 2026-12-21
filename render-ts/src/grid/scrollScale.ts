/**
 * Virtual scroll scale of one axis of {@link GridViewer}. Browsers stop sizing an element
 * somewhere between 17.9M px (Firefox) and 33.5M px (Chromium, WebKit); a 1,048,576-row
 * sheet at 200 % with 20 px rows is 42M px. Past `GRID_MAX_SCROLL_PX` the spacer stays at
 * that size and a scroll pixel stands for `factor` content pixels, chosen so both ends map
 * exactly: scroll 0 is content 0 and the last scroll position shows the last row.
 *
 * A position set through {@link ScrollScale.toScroll} is remembered: reading the scroll
 * element back (rounded by the browser) within a pixel of it gives the exact content
 * position again, so `scrollToCell` lands on the cell and a zoom keeps its top-left cell.
 * While the content fits (`factor` 1) both directions are the identity.
 */

/** Largest spacer, CSS pixels, per axis. */
export const GRID_MAX_SCROLL_PX = 16_000_000;

export class ScrollScale {
  /** Content pixels per scroll pixel; 1 while the content fits under the cap. */
  factor = 1;
  /** Largest content position (content − viewport) while scaled. */
  private maxContent = 0;
  private pinned: { scroll: number; content: number } | null = null;

  constructor(private readonly cap = GRID_MAX_SCROLL_PX) {}

  /**
   * Sizes the axis: content and viewport extent (CSS px). Returns the spacer size and, when the
   * factor changed, the scroll position that keeps the content position `scroll()` read under
   * the old factor (null: leave the scroll element as it is).
   */
  size(content: number, client: number, scroll: () => number): { spacer: number; scroll: number | null } {
    const want = Math.max(content, client);
    const fits = want <= this.cap || client >= this.cap;
    const factor = fits ? 1 : (content - client) / (this.cap - client);
    if (factor === this.factor) {
      this.maxContent = fits ? 0 : content - client;
      return { spacer: fits ? want : this.cap, scroll: null };
    }
    const at = this.toContent(scroll());
    this.pinned = null;
    this.factor = factor;
    this.maxContent = fits ? 0 : content - client;
    return { spacer: fits ? want : this.cap, scroll: this.toScroll(at) };
  }

  /** Content position of a scroll position. */
  toContent(scroll: number): number {
    if (this.factor === 1) return scroll;
    const p = this.pinned;
    if (p && Math.abs(scroll - p.scroll) <= 1) return p.content;
    this.pinned = null;
    return Math.min(this.maxContent, Math.max(0, scroll * this.factor));
  }

  /** Scroll position showing a content position; remembers the pair (see the module notes). */
  toScroll(content: number): number {
    if (this.factor === 1) return content;
    const c = Math.min(this.maxContent, Math.max(0, content));
    const scroll = c / this.factor;
    this.pinned = { scroll, content: c };
    return scroll;
  }
}
