/**
 * Text selection on the current slide: press and drag selects between two carets in
 * reading order (across lines and shapes, `slideSelection.ts`), a double click a word, a triple
 * click a paragraph, Shift+click moves the focus. The selection belongs to one slide; another
 * slide drops it. Its place for the host is a quote on the slide (`#s2:"…"`, short) or, when
 * long, its shape (all in one) or the slide.
 */
import { computed, shallowRef } from "vue";
import { QUOTE_PLACE_CHARS } from "../text/limits";
import type { DocumentTarget } from "../document/host";
import type { PptxSlideLayout } from "./types";
import type { SlideMark } from "./SlideCanvas.vue";
import {
  caretAt,
  charAt,
  compareSlideCarets,
  paragraphAt,
  rangeRects,
  rangeText,
  readingOrder,
  shapeKey,
  shapesOf,
  wordAt,
  type SlideCaret,
  type SlideReading,
} from "./slideSelection";

export interface Sel {
  slide: number;
  anchor: SlideCaret;
  focus: SlideCaret;
}

export function useSlideSelection(o: { layout: () => PptxSlideLayout | null; slide: () => number }) {
  const sel = shallowRef<Sel | null>(null);
  let dragging = false;

  /** The current slide's text in reading order (one slide at a time, cached per layout). */
  let cached: { layout: PptxSlideLayout; slide: number; reading: SlideReading } | null = null;
  function reading(): SlideReading | null {
    const l = o.layout();
    if (!l) return null;
    const slide = o.slide();
    if (!cached || cached.layout !== l || cached.slide !== slide) cached = { layout: l, slide, reading: readingOrder(l, slide) };
    return cached.reading;
  }

  /** The selection in reading order on the current slide; null when collapsed or elsewhere. */
  const range = computed<[SlideCaret, SlideCaret] | null>(() => {
    const s = sel.value;
    const r = reading();
    if (!s || !r || s.slide !== o.slide() || !r.lines.length) return null;
    const d = compareSlideCarets(s.anchor, s.focus);
    if (d === 0) return null;
    return d < 0 ? [s.anchor, s.focus] : [s.focus, s.anchor];
  });

  const text = computed(() => {
    const r = range.value;
    const rd = reading();
    return r && rd ? rangeText(rd, r[0], r[1]).trim() : "";
  });

  const marks = computed<SlideMark[]>(() => {
    const r = range.value;
    const rd = reading();
    return r && rd ? rangeRects(rd, r[0], r[1]).map((rect) => ({ rect, kind: "sel" as const })) : [];
  });

  const place = computed<DocumentTarget | null>(() => {
    const r = range.value;
    const rd = reading();
    const t = text.value;
    const l = o.layout();
    if (!r || !rd || !t || !l) return null;
    const slide = o.slide() + 1;
    const quote = t.replace(/\s+/g, " ").trim();
    if (Array.from(quote).length <= QUOTE_PLACE_CHARS) return { kind: "slide", slide, quote };
    const blocks = new Set(rd.lines.slice(r[0].line, r[1].line + 1).map((x) => x.block));
    if (blocks.size === 1) {
      const id = rd.blocks[rd.lines[r[0].line].block].shape;
      const shape = shapesOf(l, o.slide()).find((s) => s.id === id);
      if (shape) return { kind: "slide", slide, shape: shapeKey(l, o.slide(), shape) };
    }
    return { kind: "slide", slide };
  });

  /** Places the caret at a slide point, or moves the focus there (`extend`, a Shift+click);
   * false when the point is not on text. */
  function start(x: number, y: number, extend = false): boolean {
    const rd = reading();
    const l = o.layout();
    const slide = o.slide();
    const s = sel.value;
    if (extend && s && s.slide === slide && rd) {
      const c = caretAt(rd, x, y, false);
      if (c) {
        sel.value = { ...s, focus: c };
        dragging = true;
        return true;
      }
    }
    const c = rd && l ? caretAt(rd, x, y, true, shapesOf(l, slide)) : null;
    if (!c) {
      sel.value = null;
      return false;
    }
    sel.value = { slide, anchor: c, focus: c };
    dragging = true;
    return true;
  }

  /** Drags the focus to a point (the nearest line of the slide). */
  function move(x: number, y: number) {
    const s = sel.value;
    const rd = reading();
    if (!dragging || !s || !rd || s.slide !== o.slide()) return;
    const c = caretAt(rd, x, y, false);
    if (c && compareSlideCarets(c, s.focus) !== 0) sel.value = { ...s, focus: c };
  }

  function end() {
    dragging = false;
  }

  /** Selects the word (2) or the paragraph (3) under a point; false without text there. */
  function selectAt(x: number, y: number, clicks: 2 | 3): boolean {
    const rd = reading();
    const c = rd ? charAt(rd, x, y) : null;
    dragging = false;
    const taken = !rd || !c ? null : clicks === 2 ? wordAt(rd, x, y) : paragraphAt(rd, c);
    if (!taken) return false;
    sel.value = { slide: o.slide(), anchor: taken[0], focus: taken[1] };
    return range.value !== null;
  }

  /** Selects carets on the current slide (a quote target, tests). */
  function select(anchor: SlideCaret, focus: SlideCaret) {
    sel.value = { slide: o.slide(), anchor, focus };
  }

  function clear() {
    dragging = false;
    sel.value = null;
  }

  return { sel, range, text, marks, place, reading, start, move, end, selectAt, select, clear, dragging: () => dragging };
}
