/**
 * The Word page view's geometry (split out of WordPagesViewer): body size, zoom (fit or 50-200 %,
 * keeping an anchor point still), page tops, the visible page range, scrolling and the page
 * indicator's current page.
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch, type Ref } from "vue";
import type { DocxHeadingInfo, DocxPageLayout } from "./types";
import { pageParts, type PagePart } from "./pageParts";
import { pinchZoom } from "./pinchZoom";

/** Space around and between pages, CSS px. */
export const PAD = 24;
export const GAP = 16;
/** CSS px per point at 100 % (Word's 100 % is 96 dpi). */
export const PX_PER_PT = 96 / 72;
export type ZoomMode = "fit" | number;
const ZOOMS = [50, 67, 75, 90, 100, 110, 125, 150, 175, 200];

/** A document point (page, points from its top-left) and where it sits in the view (CSS px). */
export interface ZoomAnchor {
  page: number;
  xPt: number;
  yPt: number;
  vx: number;
  vy: number;
}

/** After so long without a scroll the view is at rest. */
const REST_MS = 150;

export function useWordView(o: { layout: () => DocxPageLayout | null; bodyRef: Ref<HTMLElement | null>; onScrolled: (scrollTop: number) => void }) {
  const { bodyRef } = o;
  const bodyW = ref(800);
  const bodyH = ref(600);
  const scrollTop = ref(0);
  /** CSS px of the last scroll, down is positive; 0 at rest. */
  const moving = ref(0);
  let rest: ReturnType<typeof setTimeout> | undefined;
  const dpr = ref(typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1);
  const zoom = ref<ZoomMode>("fit");
  const visibleRange = shallowRef<[number, number]>([0, -1]);
  const layout = computed(() => o.layout());

  const wanted = computed(() => {
    const [a, b] = visibleRange.value;
    const n = layout.value?.pageCount ?? 0;
    const out: number[] = [];
    for (let p = Math.max(0, a - 1); p <= Math.min(n - 1, b + 1); p++) out.push(p);
    return out;
  });

  const maxWidthPt = computed(() => Math.max(1, ...(layout.value?.pages.map((p) => p.width) ?? [612])));
  const scale = computed(() => {
    if (zoom.value === "fit") return Math.min(4, Math.max(0.2, (bodyW.value - 2 * PAD) / maxWidthPt.value));
    return (zoom.value / 100) * PX_PER_PT;
  });
  const zoomPercent = computed(() => Math.round((scale.value / PX_PER_PT) * 100));

  /** Top of each page in the scroll area (CSS px), and the end. */
  const tops = computed(() => {
    const out: number[] = [];
    let y = PAD;
    for (const p of layout.value?.pages ?? []) {
      out.push(y);
      y += Math.round(p.height * scale.value) + GAP;
    }
    out.push(y - GAP + PAD);
    return out;
  });
  const contentW = computed(() => Math.max(bodyW.value, Math.round(maxWidthPt.value * scale.value) + 2 * PAD));
  const pageLeft = (p: number) => {
    const w = Math.round((layout.value?.pages[p]?.width ?? 0) * scale.value);
    return Math.max(PAD, Math.round((contentW.value - w) / 2));
  };

  /** What of the wanted pages is drawn. The same map as long as nothing of it changes. */
  const parts = computed<ReadonlyMap<number, PagePart>>((before) => {
    const pages = layout.value?.pages ?? [];
    return pageParts(
      {
        pages: wanted.value.filter((p) => p < pages.length),
        top: (p) => tops.value[p],
        height: (p) => Math.round(pages[p].height * scale.value),
        width: Math.round(maxWidthPt.value * scale.value),
        scrollTop: scrollTop.value,
        moving: moving.value,
        view: bodyH.value,
        dpr: dpr.value,
      },
      before,
    );
  });

  function updateRange() {
    const n = layout.value?.pageCount ?? 0;
    if (!n) {
      visibleRange.value = [0, -1];
      return;
    }
    const top = scrollTop.value;
    const bottom = top + bodyH.value;
    let a = 0;
    while (a < n - 1 && tops.value[a + 1] - GAP <= top) a++;
    let b = a;
    while (b < n - 1 && tops.value[b + 1] < bottom) b++;
    const prev = visibleRange.value;
    if (prev[0] !== a || prev[1] !== b) visibleRange.value = [a, b];
  }

  /** The page at a third of the view (the indicator's "current" page). */
  const currentPage = computed(() => {
    const n = layout.value?.pageCount ?? 0;
    const y = scrollTop.value + bodyH.value / 3;
    let p = 0;
    while (p < n - 1 && tops.value[p + 1] <= y) p++;
    return p;
  });

  watch([tops, bodyH], updateRange);

  function onScroll() {
    const el = bodyRef.value;
    if (!el) return;
    moving.value = el.scrollTop - scrollTop.value;
    clearTimeout(rest);
    rest = setTimeout(() => (moving.value = 0), REST_MS);
    scrollTop.value = el.scrollTop;
    updateRange();
    o.onScrolled(el.scrollTop);
  }

  function scrollToY(y: number) {
    const el = bodyRef.value;
    const v = Math.max(0, Math.round(y));
    if (el) el.scrollTop = v;
    scrollTop.value = el ? el.scrollTop || v : v;
    updateRange();
  }

  /** Scrolls so point `yPt` of page `page` sits a third down the view. */
  function reveal(page: number, yPt: number) {
    scrollToY((tops.value[page] ?? 0) + yPt * scale.value - bodyH.value / 3);
  }

  function goPage(page: number) {
    scrollToY((tops.value[page] ?? 0) - PAD / 2);
  }

  function goHeading(h: DocxHeadingInfo) {
    reveal(h.page, h.y);
  }

  let anchor: ZoomAnchor | null = null;

  /** The document point under view position (`vx`, `vy`); the view centre when omitted. */
  function anchorAt(vx = bodyW.value / 2, vy = bodyH.value / 2): ZoomAnchor | null {
    const n = layout.value?.pageCount ?? 0;
    if (!n) return null;
    const s = scale.value;
    const cy = scrollTop.value + vy;
    let page = 0;
    while (page < n - 1 && tops.value[page + 1] - GAP / 2 <= cy) page++;
    const cx = (bodyRef.value?.scrollLeft ?? 0) + vx;
    return { page, xPt: (cx - pageLeft(page)) / s, yPt: (cy - tops.value[page]) / s, vx, vy };
  }

  // A zoom keeps its anchor point still: the pointer for ⌘wheel and pinch, the view centre
  // for the buttons and keys. A resize in fit mode keeps the point at the top of the view.
  watch(scale, (now, before) => {
    const a = anchor;
    anchor = null;
    if (!before || !bodyRef.value) return;
    void nextTick(() => {
      const el = bodyRef.value;
      if (!a || !el) return scrollToY((scrollTop.value - PAD) * (now / before) + PAD);
      el.scrollLeft = Math.max(0, Math.round(pageLeft(a.page) + a.xPt * now - a.vx));
      scrollToY((tops.value[a.page] ?? 0) + a.yPt * now - a.vy);
    });
  });

  function setZoom(z: ZoomMode, at?: { x: number; y: number }) {
    const next: ZoomMode = z === "fit" ? "fit" : Math.min(200, Math.max(50, Math.round(z * 100) / 100));
    if (next === zoom.value) return;
    anchor = at ? anchorAt(at.x, at.y) : anchorAt();
    zoom.value = next;
  }
  function zoomStep(dir: 1 | -1, at?: { x: number; y: number }) {
    const cur = zoomPercent.value;
    const next = dir > 0 ? ZOOMS.find((z) => z > cur) : [...ZOOMS].reverse().find((z) => z < cur);
    setZoom(next ?? (dir > 0 ? 200 : 50), at);
  }

  /** View position (CSS px from the body's top-left) of a pointer event. */
  function viewPoint(e: { clientX: number; clientY: number }) {
    const r = bodyRef.value?.getBoundingClientRect();
    return { x: e.clientX - (r?.left ?? 0), y: e.clientY - (r?.top ?? 0) };
  }

  const pinch = pinchZoom({ percent: () => (scale.value / PX_PER_PT) * 100, setZoom, zoomStep, viewPoint });

  let observer: ResizeObserver | null = null;
  function measureBody() {
    const el = bodyRef.value;
    if (!el) return;
    bodyW.value = el.clientWidth || 800;
    bodyH.value = el.clientHeight || 600;
    dpr.value = window.devicePixelRatio || 1;
    updateRange();
  }
  onMounted(() => {
    measureBody();
    const body = bodyRef.value;
    if (body) pinch.attach(body);
    if (body && typeof ResizeObserver !== "undefined") {
      observer = new ResizeObserver(measureBody);
      observer.observe(body);
    }
  });
  onBeforeUnmount(() => {
    clearTimeout(rest);
    observer?.disconnect();
    const body = bodyRef.value;
    if (body) pinch.detach(body);
  });

  return { bodyW, bodyH, scrollTop, dpr, zoom, visibleRange, wanted, parts, scale, zoomPercent, tops, contentW, pageLeft, currentPage, updateRange, onScroll, scrollToY, reveal, goPage, goHeading, anchorAt, setZoom, zoomStep };
}
