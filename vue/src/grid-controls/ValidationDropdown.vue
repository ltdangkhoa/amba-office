<script setup lang="ts">
/**
 * The ▾ button of a list-validated cell and its list of values, in the grid's overlay. The grid
 * keeps the focus: the button and the items take no focus (mousedown is cancelled), and the
 * host's grid keys drive the list (Alt+↓, arrows, Enter, Esc) through `open` and `index`.
 *
 * A list may offer thousands of values: only the rows in view are elements, placed by their index
 * in a box as tall as the whole list.
 */
import { computed, ref, watch } from "vue";
import { Icon } from "../icon";
import { useOfficeI18n } from "../i18n";
import type { OverlayBox } from "./gridControls";

const props = defineProps<{
  /** The active cell's box in overlay pixels. */
  box: OverlayBox;
  items: string[];
  open: boolean;
  index: number;
  /** The visible grid area, overlay pixels: the list flips above the cell when it would not fit below. */
  viewWidth: number;
  viewHeight: number;
}>();
const emit = defineEmits<{ (e: "toggle"): void; (e: "pick", index: number): void; (e: "hover", index: number): void }>();

const { t } = useOfficeI18n();
const BUTTON = 18;
const LIST_MAX = 220;
const ROW = 24;
/** The list's padding above the first row and below the last, and its two borders. */
const PAD = 2;
const BORDERS = 2;
/** Rows drawn above and below the ones in view. */
const SPARE = 4;
const listEl = ref<HTMLElement | null>(null);

const buttonStyle = computed(() => {
  const size = Math.max(12, Math.min(BUTTON, props.box.height - 2));
  return { left: `${props.box.left + props.box.width - size - 1}px`, top: `${props.box.top + 1}px`, width: `${size}px`, height: `${Math.max(10, props.box.height - 2)}px` };
});

const place = computed(() => {
  const b = props.box;
  const rows = Math.min(props.items.length, 10);
  const want = Math.min(LIST_MAX, rows * ROW + 2 * PAD + BORDERS);
  const below = props.viewHeight - (b.top + b.height);
  const flip = below < want && b.top > below;
  const width = Math.max(b.width, 140);
  const left = Math.max(0, Math.min(b.left + b.width - width, props.viewWidth - width));
  const room = Math.max(60, flip ? b.top - 2 : below - 2);
  const height = Math.min(want, room);
  return { left, width, height, top: flip ? b.top - height - 1 : b.top + b.height + 1 };
});
const listStyle = computed(() => {
  const p = place.value;
  return { left: `${p.left}px`, width: `${p.width}px`, maxHeight: `${p.height}px`, top: `${p.top}px` };
});

/** How far the list is scrolled. Known before it is drawn, so it opens on the active row. */
const scrolled = ref(0);
const inView = computed(() => place.value.height - BORDERS);
const drawn = computed(() => {
  const first = Math.max(0, Math.floor((scrolled.value - PAD) / ROW) - SPARE);
  const end = Math.min(props.items.length, Math.ceil((scrolled.value + inView.value) / ROW) + SPARE);
  return Array.from({ length: Math.max(0, end - first) }, (_, n) => first + n);
});

/** Scrolls as little as shows row `i` whole. */
function show(i: number) {
  const top = i * ROW;
  const bottom = top + ROW + 2 * PAD;
  if (top < scrolled.value) scrolled.value = top;
  else if (bottom > scrolled.value + inView.value) scrolled.value = bottom - inView.value;
}

watch(
  () => [props.open, props.index, props.items] as const,
  ([open, i], old) => {
    if (!open) return;
    if (!old?.[0] || old[2] !== props.items) scrolled.value = 0;
    show(i);
  },
  { immediate: true },
);
watch(
  [listEl, scrolled],
  () => {
    if (listEl.value && listEl.value.scrollTop !== scrolled.value) listEl.value.scrollTop = scrolled.value;
  },
  { flush: "post" },
);
const onScroll = () => (scrolled.value = listEl.value?.scrollTop ?? 0);
const rowStyle = (i: number) => ({ position: "absolute", left: "0", right: "0", top: `${i * ROW}px` }) as const;

const BTN =
  "vd-btn ao:absolute ao:z-3 ao:flex ao:items-center ao:justify-center ao:p-0 ao:pointer-events-auto ao:cursor-pointer ao:text-foreground ao:border ao:rounded-[2px] ao:hover:bg-muted ao:hover:border-primary";
const btnClass = computed(() => [BTN, props.open ? "open ao:bg-muted ao:border-primary" : "ao:bg-card ao:border-border"]);
const ITEM = "vd-item ao:h-[24px] ao:leading-[24px] ao:py-0 ao:px-[10px] ao:cursor-pointer ao:whitespace-nowrap ao:overflow-hidden ao:text-ellipsis";
const ITEM_ACTIVE = "active ao:bg-primary-soft ao:text-primary";
</script>

<template>
  <button
    type="button"
    :class="btnClass"
    data-testid="canvas-validation-btn"
    :aria-label="t('validation_open')"
    :title="t('validation_open')"
    aria-haspopup="listbox"
    :aria-expanded="open"
    :style="buttonStyle"
    @pointerdown.stop
    @mousedown.stop.prevent
    @dblclick.stop
    @click.stop="emit('toggle')"
  >
    <Icon icon="mdi:menu-down" width="16" />
  </button>
  <div
    v-if="open"
    ref="listEl"
    class="vd-list ao:absolute ao:z-4 ao:box-border ao:overflow-y-auto ao:py-[2px] ao:px-0 ao:pointer-events-auto ao:text-[13px] ao:text-foreground ao:bg-card ao:border ao:border-border ao:rounded-[4px] ao:[box-shadow:0_4px_14px_rgb(0_0_0/0.22)]"
    role="listbox"
    data-testid="canvas-validation-list"
    :aria-label="t('validation_list')"
    :style="listStyle"
    @pointerdown.stop
    @mousedown.stop.prevent
    @dblclick.stop
    @wheel.stop
    @scroll.passive="onScroll"
  >
    <div role="presentation" :style="{ position: 'relative', height: `${items.length * ROW}px` }">
      <div
        v-for="i in drawn"
        :key="i"
        :class="[ITEM, i === index && ITEM_ACTIVE]"
        :style="rowStyle(i)"
        role="option"
        :aria-selected="i === index"
        :aria-posinset="i + 1"
        :aria-setsize="items.length"
        :data-i="i"
        data-testid="canvas-validation-item"
        @mousemove="emit('hover', i)"
        @click.stop="emit('pick', i)"
      >{{ items[i] }}</div>
    </div>
  </div>
</template>
