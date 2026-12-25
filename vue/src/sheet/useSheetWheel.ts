/**
 * The canvas grid owns the wheel (see amba-office-render's `virtualScroll.ts` for why). A
 * non-passive listener on the scroller takes plain wheel and trackpad scrolling, adds the
 * deltas up, and asks for a paint; `apply`, called at the start of that paint, moves the
 * scroller, so the scrollbar and the cells change in the same frame.
 *
 * Left to the browser: Ctrl/⌘ + wheel (the zoom, `useSheetZoom`), an event another listener
 * already took or that cannot be cancelled, and a wheel over a scrollable element inside the grid that can still scroll
 * that way. The scrollbars, keys and `scrollTo` move the scroller directly as before.
 */
import { onBeforeUnmount, onMounted, watch, type Ref } from "vue";
import { ScrollAccumulator, innerScrollTakes, normalizeWheel } from "amba-office-render";

/** One mouse-wheel line: a default row at 100 %, as Excel scrolls (view pixels). */
export const LINE_VIEW_PX = 20;

export function useSheetWheel(o: {
  scroller: Ref<HTMLElement | null>;
  zoom: () => number;
  schedule: () => void;
  /** Called for each wheel event taken (measuring). */
  onScroll?: () => void;
}) {
  const acc = new ScrollAccumulator();

  function onWheel(e: WheelEvent) {
    // An event that cannot be cancelled scrolls natively anyway.
    if (e.ctrlKey || e.metaKey || e.defaultPrevented || !e.cancelable) return;
    const s = o.scroller.value;
    if (!s || (!e.deltaX && !e.deltaY)) return;
    const raw = normalizeWheel(e, LINE_VIEW_PX * o.zoom(), { width: s.clientWidth, height: s.clientHeight });
    if (innerScrollTakes(e.target, s, raw)) return;
    e.preventDefault();
    // Both axes pass through as the trackpad sends them: no rail lock, so a sideways
    // swipe can turn vertical at once, as with native scrolling.
    if (!raw.dx && !raw.dy) return;
    acc.add(raw);
    o.onScroll?.();
    o.schedule();
  }

  /** Moves the scroller by the deltas waiting; call at the start of a paint. */
  function apply() {
    const s = o.scroller.value;
    if (!s || !acc.pending) return;
    const max = { left: s.scrollWidth - s.clientWidth, top: s.scrollHeight - s.clientHeight };
    const target = acc.take({ left: s.scrollLeft, top: s.scrollTop }, max);
    if (!target) return;
    if (target.left !== s.scrollLeft) s.scrollLeft = target.left;
    if (target.top !== s.scrollTop) s.scrollTop = target.top;
    acc.carry(target, { left: s.scrollLeft, top: s.scrollTop }, max);
  }

  onMounted(() => {
    watch(
      o.scroller,
      (el, old) => {
        old?.removeEventListener("wheel", onWheel);
        el?.addEventListener("wheel", onWheel, { passive: false });
      },
      { immediate: true },
    );
  });
  onBeforeUnmount(() => o.scroller.value?.removeEventListener("wheel", onWheel));

  return { apply, clear: () => acc.clear(), onWheel };
}
