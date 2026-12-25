/**
 * A canvas grid's zoom choice: the status bar control, Ctrl/⌘ +
 * wheel (or a trackpad pinch) and ⌘0 (back to 100 %) over the grid. It zooms the grid only; the
 * app shell takes none of these keys. The choice is remembered per file by the host
 * (`SheetZoomStore`), never written into the file: with no choice the grid opens at the zoom the
 * sheet was saved with (`zoomScale`), as Excel does (see `useSheetGrid`).
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch, type Ref } from "vue";
import { clampZoom } from "./useSheetGrid";
import type { SheetZoomStore } from "./sheetPorts";
import { anchoredScroll, clampPct, stepPct, wheelZoom, ZOOM_PRESETS, type SheetGeometry, type ViewState } from "amba-office-render";

export function useSheetZoom(o: {
  store: SheetZoomStore;
  scroller: Ref<HTMLElement | null>;
  /** The zoom the grid shows now (1 = 100 %). */
  shown: () => number;
  /** The zoom the sheet was saved with, in percent (`zoomScale`); null when it has none. */
  fileZoom?: () => number | null | undefined;
  /** What the wheel zoom anchors on: the grid's geometry, its view and its scroll. */
  anchor?: { geometry: () => SheetGeometry | null; view: () => ViewState; scrollTo: (left: number, top: number) => void };
}) {
  const key = computed(() => o.store.key());
  /** The zoom the user picked for this file; null: the zoom the sheet was saved with. */
  const choice = ref<number | null>(o.store.load());
  watch(key, () => (choice.value = o.store.load()));

  const pct = computed(() => clampPct(o.shown() * 100));
  // The sheet's own zoom stays offered, so the user can go back to it after picking another.
  const options = computed(() => {
    const own = o.fileZoom?.();
    return [...new Set([...ZOOM_PRESETS, pct.value, ...(own && own > 0 ? [clampPct(own)] : [])])].sort((a, b) => a - b);
  });

  /** Sets the zoom (1 = 100 %) as is: the wheel and the pinch keep fractions while they move. */
  function setZoom(zoom: number) {
    choice.value = clampZoom(zoom);
    o.store.save(choice.value);
  }
  /** A whole percentage from the control or a key. */
  const set = (percent: number) => setZoom(clampPct(percent) / 100);
  const step = (dir: 1 | -1) => set(stepPct(pct.value, dir));
  const reset = () => set(100);

  /**
   * ⌘0 / Ctrl+0 on the grid: back to 100 %; true when handled. ⌘+ and ⌘− are not taken: on a
   * workbook the grid already binds them (Excel's insert and delete rows/columns).
   */
  function handleKey(e: KeyboardEvent): boolean {
    if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return false;
    if (e.key !== "0" && e.code !== "Numpad0") return false;
    reset();
    return true;
  }

  /**
   * The wheel events of one tick: where the zoom and the scroll were before the first of them,
   * the zoom they lead to, and the pointer of the last. The pinch sends several events a frame;
   * they are anchored once, from that start, so none of them reads a scroll not yet applied.
   */
  let burst: { zoom: number; view: { scrollLeft: number; scrollTop: number }; target: number; x: number; y: number } | null = null;

  /** Ctrl/⌘ + wheel or a trackpad pinch; it needs a non-passive listener to stop the webview's own page zoom. */
  function onWheel(e: WheelEvent) {
    if (!(e.ctrlKey || e.metaKey)) return;
    e.preventDefault();
    const lines = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? 400 : 1;
    const el = o.scroller.value;
    const geo = o.anchor?.geometry();
    const rect = el?.getBoundingClientRect();
    const x = el && rect ? e.clientX - rect.left - el.clientLeft : 0;
    const y = el && rect ? e.clientY - rect.top - el.clientTop : 0;
    const start = !burst;
    if (!burst) burst = { zoom: o.shown(), view: { ...(o.anchor?.view() ?? { scrollLeft: 0, scrollTop: 0 }) }, target: o.shown(), x, y };
    burst.target = wheelZoom(burst.target, e.deltaY * lines);
    burst.x = x;
    burst.y = y;
    setZoom(burst.target);
    if (!start) return;
    void nextTick(() => {
      const b = burst;
      burst = null;
      if (!b || !el || !geo || !o.anchor) return;
      const next = o.shown();
      if (next === b.zoom) return;
      // The sheet point under the pointer stays under it; the scrolling pane only (see `anchoredScroll`).
      o.anchor.scrollTo(
        anchoredScroll(b.view.scrollLeft, b.x, b.zoom, next, geo.headerW + geo.frozenW),
        anchoredScroll(b.view.scrollTop, b.y, b.zoom, next, geo.headerH + geo.frozenH),
      );
    });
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

  return { choice, pct, options, set, step, reset, handleKey };
}
