<script setup lang="ts">
/**
 * The ▾ button of a list-validated cell and its list of values, in the grid's overlay. The grid
 * keeps the focus: the button and the items take no focus (mousedown is cancelled), and the
 * host's grid keys drive the list (Alt+↓, arrows, Enter, Esc) through `open` and `index`.
 */
import { computed, nextTick, ref, watch } from "vue";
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
const listEl = ref<HTMLElement | null>(null);

const buttonStyle = computed(() => {
  const size = Math.max(12, Math.min(BUTTON, props.box.height - 2));
  return { left: `${props.box.left + props.box.width - size - 1}px`, top: `${props.box.top + 1}px`, width: `${size}px`, height: `${Math.max(10, props.box.height - 2)}px` };
});

const listStyle = computed(() => {
  const b = props.box;
  const rows = Math.min(props.items.length, 10);
  const want = Math.min(LIST_MAX, rows * 24 + 6);
  const below = props.viewHeight - (b.top + b.height);
  const flip = below < want && b.top > below;
  const width = Math.max(b.width, 140);
  const left = Math.max(0, Math.min(b.left + b.width - width, props.viewWidth - width));
  const room = Math.max(60, flip ? b.top - 2 : below - 2);
  const height = Math.min(want, room);
  return { left: `${left}px`, width: `${width}px`, maxHeight: `${height}px`, top: flip ? `${b.top - height - 1}px` : `${b.top + b.height + 1}px` };
});

watch(
  () => [props.open, props.index] as const,
  async ([open, i]) => {
    if (!open) return;
    await nextTick();
    listEl.value?.querySelector<HTMLElement>(`[data-i="${i}"]`)?.scrollIntoView?.({ block: "nearest" });
  },
  { flush: "post" },
);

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
  >
    <div
      v-for="(item, i) in items"
      :key="i"
      :class="[ITEM, i === index && ITEM_ACTIVE]"
      role="option"
      :aria-selected="i === index"
      :data-i="i"
      data-testid="canvas-validation-item"
      @mousemove="emit('hover', i)"
      @click.stop="emit('pick', i)"
    >{{ item }}</div>
  </div>
</template>
