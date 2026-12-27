/**
 * Find across the slides (⌘F): the bar's text and focus, the matches in slide order, the current
 * one and the steps between them.
 */
import { computed, nextTick, ref, watch } from "vue";
import type { SlideTextKey } from "./slideMessages";
import { findInSlides, type SlideHit, type SlideParagraph } from "./slideText";

export interface SlideFindOptions {
  paragraphs: () => SlideParagraph[];
  /** Only the first slides are there. */
  partial: () => boolean;
  /** How often a slide was asked for so far. */
  asked: () => number;
  /** Shows a 0-based slide. */
  go: (slide: number) => void;
  /** Gives the keyboard focus back to the view. */
  focusRoot: () => void;
  t: (key: SlideTextKey) => string;
}

export function useSlideFind(o: SlideFindOptions) {
  const findOpen = ref(false);
  const query = ref("");
  const hits = computed<SlideHit[]>(() => (findOpen.value ? findInSlides(o.paragraphs(), query.value) : []));
  const hitIndex = ref(0);
  const findInput = ref<HTMLInputElement | null>(null);
  /** There may be hits on slides that are not there yet. */
  const findMore = computed(() => findOpen.value && !!query.value.trim() && o.partial());
  /** Nothing is found so far, though there may be more; `asked` then. */
  let waitsSince: number | null = null;
  function showFirst() {
    hitIndex.value = 0;
    const h = hits.value[0];
    waitsSince = !h && findMore.value ? o.asked() : null;
    if (h) o.go(h.slide);
  }
  watch(query, showFirst);
  watch(hits, () => waitsSince !== null && (waitsSince === o.asked() ? showFirst() : (waitsSince = null)));
  function stepHit(dir: 1 | -1) {
    const n = hits.value.length;
    if (!n) return;
    hitIndex.value = (hitIndex.value + dir + n) % n;
    o.go(hits.value[hitIndex.value].slide);
  }
  const findCount = computed(() => (hits.value.length ? `${hitIndex.value + 1}/${hits.value.length}${findMore.value ? "+" : ""}` : findMore.value ? "…" : o.t("slides_find_none")));
  async function openFind() {
    findOpen.value = true;
    await nextTick();
    findInput.value?.focus();
    findInput.value?.select();
  }
  function closeFind() {
    findOpen.value = false;
    query.value = "";
    o.focusRoot();
  }
  function onFindKeydown(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      stepHit(e.shiftKey ? -1 : 1);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      closeFind();
    }
  }

  return { findOpen, query, hits, hitIndex, findMore, findInput, stepHit, findCount, openFind, closeFind, onFindKeydown };
}
