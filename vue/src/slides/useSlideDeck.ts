/**
 * Layout and slides of the canvas slide view: loads `pptx_slide_layout`, fetches
 * and decodes the slides asked for (`pptx_slide`, deduplicated, at most three at a time), and
 * reads the deck again when the host's file version changes or a slide answers with a conflict.
 * Decoded slides are kept for the thumbnails up to `SLIDE_BYTES`; beyond, those farthest from what is
 * shown go, and are asked for again when the view comes near them. A new
 * version of the same deck keeps the decoded slides its digests say are unchanged and draws the
 * changed current slide before it swaps in (office-perf): an edit fetches one slide, not all.
 */
import { getCurrentScope, onScopeDispose, ref, shallowRef, watch, type Ref } from "vue";
import { decodeDisplayList, type DisplayList, decodedImageCount } from "amba-office-render";
import { pictures } from "./pictures";
import type { SlidePort } from "./port";
import type { PptxSlideLayout } from "./types";

/** Slide requests in flight at once. */
const PARALLEL = 3;
/** Decoded slides kept beside those wanted, about 64 MB. */
export const SLIDE_BYTES = 64 * 1024 * 1024;
/** Slides a deck is first shown with. */
const FIRST_SLIDES = 12;

export interface SlideDeckOptions {
  /** The file, its reads and the language chart and object stand-ins are labelled in.
   * A view that goes away but still writes what was typed keeps its deck until that is done. */
  port: Pick<SlidePort, "file" | "host" | "errorText" | "isStale" | "locale" | "closing" | "live" | "onMemoryReport">;
  /** Slides on screen first (the current one): a new version swaps in with them drawn. */
  first?: () => number[];
}

/** About what a decoded slide holds: its pictures as they are in the file, and what it draws. */
function bytesOf(list: DisplayList): number {
  return list.images.reduce((n, image) => n + image.data.byteLength, 0) + list.items.length * 200;
}

/**
 * The decoded slides of `prev` that `next` draws the same (equal digests), at their new
 * indexes: an edit of one slide fetches that slide again, not the deck (office-perf).
 */
export function carried(prev: PptxSlideLayout | null, have: Map<number, DisplayList>, next: PptxSlideLayout): Map<number, DisplayList> {
  const out = new Map<number, DisplayList>();
  if (!prev) return out;
  const byDigest = new Map<string, DisplayList>();
  prev.slides.forEach((s, i) => {
    const list = have.get(i);
    if (s.digest && list) byDigest.set(s.digest, list);
  });
  next.slides.forEach((s, i) => {
    const list = s.digest ? byDigest.get(s.digest) : undefined;
    if (list) out.set(i, list);
  });
  return out;
}

export function useSlideDeck(o: SlideDeckOptions) {
  const { port } = o;
  const decoded = (bytes: ArrayBuffer | Uint8Array): DisplayList => {
    const list = decodeDisplayList(bytes);
    port.live?.slide(list);
    return list;
  };
  const layout = shallowRef<PptxSlideLayout | null>(null);
  /** Decoded slides of `layout`'s version; replaced (not mutated) so views update. */
  const lists = shallowRef<Map<number, DisplayList>>(new Map());
  const loading = ref(false);
  /** The first layout failed: the host shows the existing preview instead. */
  const error: Ref<string | null> = ref(null);

  let queue: number[] = [];
  let running = 0;
  /** Slides being fetched now. */
  let inflight = new Set<number>();
  let loadSeq = 0;
  let reloadedFor: PptxSlideLayout | null = null;

  /** The slides asked for last. */
  let near: number[] = [];

  /** Shows these slides; the pictures of those that are not among them any more go. */
  function show(next: Map<number, DisplayList>) {
    const stay = new Set(next.values());
    const out = [...lists.value.values()].filter((list) => !stay.has(list));
    lists.value = next;
    pictures.drop(out);
  }

  /** `map` within `SLIDE_BYTES`, without the slides farthest from those asked for last. */
  function trim(map: Map<number, DisplayList>, asked: number): Map<number, DisplayList> {
    const far = (s: number) => (s === asked ? 0 : Math.min(...near.map((n) => Math.abs(n - s))));
    let sum = 0;
    for (const list of map.values()) sum += bytesOf(list);
    if (sum <= SLIDE_BYTES) return map;
    for (const s of [...map.keys()].sort((a, b) => far(b) - far(a))) {
      if (sum <= SLIDE_BYTES || far(s) === 0) break;
      sum -= bytesOf(map.get(s)!);
      map.delete(s);
    }
    return map;
  }

  function pump() {
    const l = layout.value;
    const host = port.host();
    if (!l || !host) return;
    while (running < PARALLEL && queue.length) {
      const slide = queue.shift()!;
      if (lists.value.has(slide) || inflight.has(slide)) continue;
      running++;
      const mine = inflight;
      mine.add(slide);
      host
        .slide(slide, l.fileVersion, port.locale())
        .then((bytes) => {
          if (layout.value !== l) return;
          const next = new Map(lists.value);
          next.set(slide, decoded(bytes));
          show(trim(next, slide));
        })
        .catch((e) => {
          if (layout.value !== l) return;
          if (port.isStale(e)) {
            if (reloadedFor !== l) {
              reloadedFor = l;
              void load(true);
            }
          } else console.warn(`Slide ${slide + 1} could not be drawn:`, port.errorText(e));
        })
        .finally(() => {
          running--;
          mine.delete(slide);
          pump();
        });
    }
  }

  /** Asks for slides (in this order, ahead of those already queued; `fresh`: instead of them,
   * so what the view scrolled past is not fetched). */
  function ensure(slides: number[], fresh = false) {
    const l = layout.value;
    if (!l) return;
    near = fresh ? slides : [...near, ...slides];
    const want = [...new Set(slides)].filter((s) => s >= 0 && s < l.slideCount && !lists.value.has(s) && !inflight.has(s));
    queue = fresh ? want : [...want, ...queue.filter((s) => !want.includes(s))];
    pump();
  }

  /** The load begun last. */
  let newest: Promise<void> = Promise.resolve();
  const load = (keepSlides = false) => (newest = read(keepSlides));

  /** Reads the deck again; done when the newest version asked for is shown, also when someone else asked
   * for it meanwhile. */
  async function reload() {
    void load(true);
    for (let last = null as Promise<void> | null; last !== newest; ) await (last = newest);
  }

  async function read(keepSlides: boolean) {
    const seq = ++loadSeq;
    const host = port.host();
    if (!keepSlides) {
      layout.value = null;
      // Of another file, or with labels in another language. Nothing is drawn without a layout.
      show(new Map());
      error.value = null;
    }
    queue = [];
    inflight = new Set();
    if (!host) return;
    loading.value = !layout.value;
    // Closed a moment ago and still being written: shown once the file has its last text.
    const lastWrites = port.closing.leaving() ? null : port.closing.held();
    if (lastWrites) {
      await lastWrites;
      if (seq !== loadSeq) return;
    }
    try {
      if (!keepSlides && host.firstSlides) {
        const start = await host.firstSlides(Math.max(FIRST_SLIDES, ...(o.first?.() ?? []).map((s) => s + 1)), port.locale());
        port.live?.layout(start);
        if (seq !== loadSeq) return;
        layout.value = start;
        if (!start.partial) return;
        loading.value = false;
        keepSlides = true;
      }
      const l = await host.layout(port.locale());
      port.live?.layout(l);
      if (seq !== loadSeq) return;
      if (layout.value && !layout.value.partial && l.fileVersion === layout.value.fileVersion) return;
      const next = keepSlides ? carried(layout.value, lists.value, l) : new Map<number, DisplayList>();
      // The slides shown first that changed are drawn before the swap: never a blank frame.
      const first = [...new Set(o.first?.() ?? [])].filter((s) => s >= 0 && s < l.slideCount && !next.has(s));
      if (keepSlides && layout.value && first.length) {
        const got = await Promise.allSettled(first.map((s) => host.slide(s, l.fileVersion, port.locale()).then(decoded)));
        if (seq !== loadSeq) return;
        if (got.some((r) => r.status === "rejected" && port.isStale(r.reason))) return void load(true);
        got.forEach((r, i) => r.status === "fulfilled" && next.set(first[i], r.value));
        const fetched = got.flatMap((r) => (r.status === "fulfilled" ? [r.value] : []));
        await Promise.all(fetched.map((list) => pictures.decode(list)));
        if (seq !== loadSeq) return pictures.drop(fetched);
      }
      // Slides on their way to the first layout are asked for again.
      inflight = new Set();
      show(next);
      layout.value = l;
    } catch (e) {
      if (seq !== loadSeq) return;
      // Its first slides alone are not the deck.
      if (layout.value?.partial) {
        layout.value = null;
        show(new Map());
      }
      if (!layout.value) error.value = port.errorText(e);
      else console.warn("Failed to draw the changed deck again:", port.errorText(e));
    } finally {
      if (seq === loadSeq) loading.value = false;
    }
  }

  let shownKey = "";
  watch(
    () => JSON.stringify([port.file.key(), port.file.version() ?? null, port.locale()]),
    () => {
      // A language change draws the deck again from the start (its labels change).
      const key = JSON.stringify([port.file.key(), port.locale()]);
      const same = key === shownKey;
      shownKey = key;
      void load(same);
    },
    { immediate: true },
  );

  // Memory readout: decoded slides plus the images decoded for them.
  const offMemory = port.onMemoryReport?.(() => {
    let images = 0;
    for (const list of lists.value.values()) images += decodedImageCount(list);
    return lists.value.size + images;
  });
  if (offMemory && getCurrentScope()) onScopeDispose(offMemory);
  // The view closed: answers still on their way are dropped and the decoded slides (and their
  // bitmaps) are let go at once, or as soon as the text typed last is written.
  if (getCurrentScope()) {
    const free = () => {
      loadSeq++;
      queue = [];
      inflight = new Set();
      show(new Map());
      layout.value = null;
      reloadedFor = null;
    };
    onScopeDispose(() => {
      const last = port.closing.leaving();
      if (last) void last.then(free);
      else free();
    });
  }

  return { layout, lists, loading, error, ensure, reload };
}
