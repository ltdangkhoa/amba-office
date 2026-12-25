<script setup lang="ts">
/**
 * The slide view's thumbnail strip with the user's structure edits: a
 * "+" button (new slide after the selection), ⇧/⌘-click multi-selection, drag and drop to
 * reorder with a drop line, and Delete/Backspace while the strip has the focus. The edits
 * themselves are the viewer's (`useSlideEdits`); this component reports intents only.
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Icon } from "../icon";
import { HelpTip } from "../help-tip";
import { useSlidePort } from "./port";
import type { SlideTextKey } from "./slideMessages";
import type { DisplayList } from "amba-office-render";
import type { PptxSlideLayout } from "./types";
import SlideCanvas from "./SlideCanvas.vue";
import { listHeight, revealScroll, slideTop, stripWindow, type StripWindow } from "./slideStripWindow";

const props = defineProps<{
  layout: PptxSlideLayout;
  lists: Map<number, DisplayList>;
  current: number;
  /** Selected slides, 0-based. */
  selected: number[];
  thumbScale: number;
  dpr: number;
  /** The file is a deck the user may edit (the edit controls show). */
  editable: boolean;
  /** An edit may run now (not busy, not saving). */
  canEdit: boolean;
  /** 0-based slides the host points at (`SlideExtras.flashedSlides`): their look is its own, by the class `sdv-thumb--flashed`. */
  flashed?: number[];
}>();

const emit = defineEmits<{
  (e: "pick", slide: number, mods: { shift: boolean; toggle: boolean }): void;
  (e: "add"): void;
  (e: "remove"): void;
  /** Move `slides` before the slide at `gap` (0-based; the slide count: at the end). */
  (e: "move", slides: number[], gap: number): void;
  (e: "menu", event: MouseEvent, slide: number): void;
  /** The thumbnails in or near the view changed (the viewer asks for their rasters). */
  (e: "window", w: StripWindow): void;
}>();

const { t } = useSlidePort<SlideTextKey>();
const stripRef = ref<HTMLElement | null>(null);
const dragFrom = ref<number | null>(null);
/** Where the dragged slides would land (0-based gap), shown as a line. */
const dropGap = ref<number | null>(null);

// ─── Virtual window: only the thumbnails in or near the view are in the page ───
const listRef = ref<HTMLElement | null>(null);
const itemH = computed(() => Math.max(1, Math.round(props.layout.height * props.thumbScale)));
const total = computed(() => listHeight(props.layout.slideCount, itemH.value));
const win = ref<StripWindow>(windowNow());
/** Thumbnails in the page: the window, and the one being dragged wherever the strip scrolled. */
const shown = computed(() => {
  const out: number[] = [];
  const from = dragFrom.value;
  for (let i = win.value.start; i < win.value.end; i++) out.push(i);
  if (from !== null && from >= 0 && from < props.layout.slideCount && (from < win.value.start || from >= win.value.end)) out.push(from);
  return out.sort((a, b) => a - b);
});

function offsetNow(): number {
  return listRef.value?.offsetTop ?? 0;
}
function windowNow(): StripWindow {
  const el = stripRef.value;
  return stripWindow({ scrollTop: el?.scrollTop ?? 0, viewport: el?.clientHeight ?? 0, offset: offsetNow(), stride: itemH.value + 10, count: props.layout.slideCount });
}
function recompute() {
  const next = windowNow();
  const w = win.value;
  if (next.start === w.start && next.end === w.end && next.firstVisible === w.firstVisible && next.lastVisible === w.lastVisible) return;
  win.value = next;
}
watch(win, (w) => emit("window", w), { immediate: true });
watch([itemH, () => props.layout.slideCount, () => props.editable], () => void nextTick(recompute));

/** Scrolls so thumbnail `slide` is fully in view (the window follows at once). */
function reveal(slide: number) {
  const el = stripRef.value;
  if (!el || slide < 0 || slide >= props.layout.slideCount) return;
  const to = revealScroll({ index: slide, scrollTop: el.scrollTop, viewport: el.clientHeight, offset: offsetNow(), itemH: itemH.value });
  if (to === null) return;
  el.scrollTop = to;
  recompute();
}

let observer: ResizeObserver | null = null;
onMounted(() => {
  recompute();
  reveal(props.current);
  if (typeof ResizeObserver !== "undefined" && stripRef.value) {
    observer = new ResizeObserver(recompute);
    observer.observe(stripRef.value);
  }
});
onBeforeUnmount(() => observer?.disconnect());

function onClick(e: MouseEvent, slide: number) {
  // WebKit does not focus a clicked button: the strip takes the focus for Delete.
  stripRef.value?.focus({ preventScroll: true });
  emit("pick", slide, { shift: e.shiftKey, toggle: e.metaKey || e.ctrlKey });
}

function onKeydown(e: KeyboardEvent) {
  if (!props.editable || e.metaKey || e.ctrlKey || e.altKey) return;
  if (e.key === "Delete" || e.key === "Backspace") {
    e.preventDefault();
    e.stopPropagation();
    emit("remove");
  }
}

function onDragStart(e: DragEvent, slide: number) {
  if (!props.canEdit) {
    e.preventDefault();
    return;
  }
  dragFrom.value = slide;
  if (e.dataTransfer) {
    e.dataTransfer.effectAllowed = "move";
    // Some engines start a drag only with data set.
    e.dataTransfer.setData("text/plain", String(slide + 1));
  }
}

function gapAt(e: DragEvent, slide: number): number {
  const r = (e.currentTarget as HTMLElement | null)?.getBoundingClientRect();
  if (!r || r.height <= 0) return slide;
  return e.clientY < r.top + r.height / 2 ? slide : slide + 1;
}

function onDragOver(e: DragEvent, slide: number) {
  if (dragFrom.value === null) return;
  e.preventDefault();
  if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
  dropGap.value = gapAt(e, slide);
}

function endDrag() {
  dragFrom.value = null;
  dropGap.value = null;
}

function onDrop(e: DragEvent, slide: number) {
  const from = dragFrom.value;
  if (from === null) return;
  e.preventDefault();
  const gap = gapAt(e, slide);
  endDrag();
  emit("move", props.selected.includes(from) ? props.selected : [from], gap);
}

defineExpose({ focus: () => stripRef.value?.focus({ preventScroll: true }), dropGap, dragFrom, reveal, win });
</script>

<template>
  <div ref="stripRef" class="sdv-thumbs" tabindex="-1" data-testid="slides-thumbs" :data-slide-count="layout.slideCount" @keydown="onKeydown" @dragleave.self="dropGap = null" @scroll.passive="recompute">
    <div v-if="editable" class="sdv-strip-head">
      <button
        type="button"
        class="sdv-add"
        :disabled="!canEdit"
        :title="t('slides_add')"
        :aria-label="t('slides_add')"
        data-testid="slides-add"
        @click="emit('add')"
      >
        <Icon icon="mdi:plus" width="16" />
      </button>
      <HelpTip :text="t('slides_strip_tip')" testid="slides-strip-help" side="right" />
    </div>
    <div ref="listRef" class="sdv-thumb-list" :style="{ height: `${total}px` }">
    <button
      v-for="i in shown.map((x) => x + 1)"
      :key="i - 1"
      type="button"
      class="sdv-thumb"
      :class="{
        'sdv-thumb--hidden': layout.slides[i - 1]?.hidden,
        'sdv-thumb--selected': selected.length > 1 && selected.includes(i - 1),
        'sdv-thumb--drop-before': dropGap === i - 1,
        'sdv-thumb--drop-after': dropGap === layout.slideCount && i === layout.slideCount,
        'sdv-thumb--flashed': flashed?.includes(i - 1),
      }"
      :data-slide="i - 1"
      :data-flashed="flashed?.includes(i - 1) ? 'true' : undefined"
      :data-selected="selected.includes(i - 1) ? 'true' : undefined"
      :aria-label="t('slides_slide_of', { slide: i, total: layout.slideCount })"
      :aria-current="i - 1 === current ? 'true' : undefined"
      :aria-pressed="selected.includes(i - 1)"
      :style="{ top: `${slideTop(i - 1, itemH)}px`, height: `${itemH}px` }"
      :draggable="editable"
      @click="onClick($event, i - 1)"
      @contextmenu="emit('menu', $event, i - 1)"
      @dragstart="onDragStart($event, i - 1)"
      @dragover="onDragOver($event, i - 1)"
      @drop="onDrop($event, i - 1)"
      @dragend="endDrag"
    >
      <span class="sdv-thumb-num">{{ i }}</span>
      <SlideCanvas
        :slide="i - 1"
        :list="lists.get(i - 1) ?? null"
        :width-pt="layout.width"
        :height-pt="layout.height"
        :scale="thumbScale"
        :dpr="dpr"
        :outlined="i - 1 === current || (selected.length > 1 && selected.includes(i - 1))"
        thumb
      />
    </button>
    </div>
  </div>
</template>

<style scoped>
.sdv-thumbs {
  flex: 0 0 auto;
  width: 168px;
  overflow-y: auto;
  padding: 8px 8px 8px 4px;
  display: flex;
  flex-direction: column;
  gap: 10px;
  position: relative;
  background: var(--ao-color-card);
  border-right: 1px solid var(--ao-color-border);
  outline: none;
}

.sdv-strip-head {
  display: flex;
  align-items: center;
  gap: 4px;
  padding-left: 24px;
}

.sdv-add {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border-radius: 6px;
  color: var(--ao-color-muted-foreground);
}

.sdv-add:hover {
  color: var(--ao-color-foreground);
  background: var(--ao-color-muted);
}

.sdv-add:disabled {
  opacity: 0.4;
  pointer-events: none;
}

.sdv-thumb-list {
  position: relative;
  flex: 0 0 auto;
}

.sdv-thumb {
  position: absolute;
  left: 0;
  right: 0;
  display: flex;
  align-items: flex-start;
  gap: 6px;
  text-align: left;
}

.sdv-thumb--hidden :deep(.slide-canvas) {
  opacity: 0.5;
}

.sdv-thumb--drop-before::before, .sdv-thumb--drop-after::after {
  content: "";
  position: absolute;
  left: 24px;
  right: 0;
  height: 2px;
  border-radius: 1px;
  background: var(--ao-color-primary);
  pointer-events: none;
}

.sdv-thumb--drop-before::before {
  top: -6px;
}

.sdv-thumb--drop-after::after {
  bottom: -6px;
}

.sdv-thumb-num {
  width: 18px;
  font-size: 12px;
  text-align: right;
  color: var(--ao-color-muted-foreground);
  font-variant-numeric: tabular-nums;
}
</style>
