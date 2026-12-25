<script setup lang="ts">
/**
 * A context menu at a point of the window: `ContextMenuList` in a box that keeps inside the
 * window, takes the focus and gives it back. A press outside, scrolling, Escape and leaving the
 * window close it. A picked item runs once the menu is gone, so it can open its own view.
 */
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import ContextMenuList from "./ContextMenuList.vue";
import type { ContextMenuItem } from "./contextMenuModel";

const props = defineProps<{
  /** Where the menu opens, in client coordinates, and its items. */
  at: { x: number; y: number };
  items: ContextMenuItem[];
  /** What the menu is for, to a screen reader. */
  label?: string;
}>();
const emit = defineEmits<{ (e: "close"): void }>();

const EDGE_PAD = 8;
const box = ref<HTMLElement | null>(null);
const list = ref<InstanceType<typeof ContextMenuList> | null>(null);
const place = ref<{ x: number; y: number } | null>(null);
/** What had the focus when the menu opened. */
let before: HTMLElement | null = null;

async function open() {
  place.value = null;
  await nextTick();
  if (!box.value) return;
  const { width, height } = box.value.getBoundingClientRect();
  const inside = (at: number, size: number, end: number) => Math.max(EDGE_PAD, Math.min(at, end - size - EDGE_PAD));
  place.value = { x: inside(props.at.x, width, window.innerWidth), y: inside(props.at.y, height, window.innerHeight) };
  // A hidden element cannot take the focus.
  await nextTick();
  list.value?.focusFirst();
}

function giveBack() {
  const inMenu = document.activeElement === document.body || own(document.activeElement);
  if (inMenu && before?.isConnected) before.focus({ preventScroll: true });
}
const own = (el: EventTarget | null) => el instanceof Element && (!!box.value?.contains(el) || !!el.closest("[data-ctx-submenu]"));

function pick(item: ContextMenuItem) {
  giveBack();
  emit("close");
  void nextTick(() => item.run());
}
function close() {
  giveBack();
  emit("close");
}
const onOutside = (e: Event) => own(e.target) || close();
/** A text field that scrolls inside itself moves nothing under the menu. */
const onScroll = (e: Event) => e.target instanceof HTMLTextAreaElement || e.target instanceof HTMLInputElement || onOutside(e);
/** Keys reach the menu wherever the focus went. */
function onKey(e: KeyboardEvent) {
  if (own(e.target)) return;
  e.preventDefault();
  e.stopPropagation();
  if (e.key === "Escape") close();
  else list.value?.focusFirst();
}

watch(() => props.at, open);
onMounted(() => {
  before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  // `pointerdown`, not `mousedown`: a canvas that prevents the default of the first gets no second.
  window.addEventListener("pointerdown", onOutside, true);
  window.addEventListener("scroll", onScroll, true);
  window.addEventListener("keydown", onKey, true);
  window.addEventListener("blur", close);
  void open();
});
onBeforeUnmount(() => {
  window.removeEventListener("pointerdown", onOutside, true);
  window.removeEventListener("scroll", onScroll, true);
  window.removeEventListener("keydown", onKey, true);
  window.removeEventListener("blur", close);
});
</script>

<template>
  <Teleport to="body">
    <div
      ref="box"
      role="menu"
      :aria-label="label"
      class="ao:fixed ao:z-[99999] ao:min-w-[210px] ao:max-w-[320px] ao:max-h-[calc(100vh-16px)] ao:overflow-y-auto ao:p-[6px] ao:text-xs ao:bg-card ao:border ao:border-border ao:rounded-[12px] ao:[box-shadow:0_10px_30px_-5px_rgb(0_0_0/0.3)] ao:select-none"
      data-testid="context-menu"
      :style="{ left: `${place?.x ?? 0}px`, top: `${place?.y ?? 0}px`, visibility: place ? 'visible' : 'hidden' }"
      @contextmenu.prevent
    >
      <ContextMenuList ref="list" :items="items" @pick="pick" @close-all="close" />
    </div>
  </Teleport>
</template>
