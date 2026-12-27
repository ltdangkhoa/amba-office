<script setup lang="ts">
/**
 * One level of a context menu: rows with a fixed icon column, right-aligned shortcut hints and
 * flyout submenus. A submenu opens on hover (short delay, safe triangle toward it) and on
 * ArrowRight / Enter; ArrowLeft / Escape closes it. It flips left when the right has no room and
 * up when below has none, and stays inside the window. Submenus are teleported to the body, so
 * a scrolling or blurred parent menu cannot clip or re-anchor them. A host with a menu box of its
 * own puts the list in it; `ContextMenu` is one ready to use.
 */
import { nextTick, onBeforeUnmount, ref } from "vue";
import { Icon } from "../icon";
import { flyoutPlacement, inSafeTriangle, type ContextMenuItem } from "./contextMenuModel";

defineOptions({ name: "ContextMenuList" });

const props = defineProps<{
  items: ContextMenuItem[];
  /** The submenu level: 0 is the menu itself. */
  depth?: number;
}>();

const emit = defineEmits<{
  (e: "pick", item: ContextMenuItem): void;
  /** Escape / ArrowLeft in a submenu: the parent closes it and takes the focus back. */
  (e: "closeSelf"): void;
  /** Escape in the top level: close the whole menu. */
  (e: "closeAll"): void;
}>();

const HOVER_OPEN_MS = 140;
const SAFE_MS = 260;

const listRef = ref<HTMLElement | null>(null);
const openId = ref<string | null>(null);
const flyRef = ref<HTMLElement | null>(null);
const flyPos = ref<{ x: number; y: number; side: "right" | "left" } | null>(null);
function setFly(el: unknown) {
  flyRef.value = el instanceof HTMLElement ? el : null;
}

let timer: ReturnType<typeof setTimeout> | null = null;
let prevPoint: { x: number; y: number } | null = null;
let lastPoint: { x: number; y: number } | null = null;

function clearTimer() {
  if (timer) clearTimeout(timer);
  timer = null;
}
onBeforeUnmount(clearTimer);

function rowButtons(): HTMLButtonElement[] {
  return Array.from(listRef.value?.children ?? []).filter((el): el is HTMLButtonElement => el.matches("button.context-menu-row:not(:disabled)"));
}
function rowFor(id: string): HTMLButtonElement | null {
  return Array.from(listRef.value?.children ?? []).find((el): el is HTMLButtonElement => el instanceof HTMLButtonElement && el.dataset.itemId === id) ?? null;
}

async function openSub(item: ContextMenuItem, focusFirst: boolean) {
  if (item.disabled || !item.children?.length) return;
  clearTimer();
  openId.value = item.id;
  flyPos.value = null;
  await nextTick();
  const row = rowFor(item.id);
  const fly = flyRef.value;
  if (!row || !fly) return;
  const a = row.getBoundingClientRect();
  const box = fly.getBoundingClientRect();
  flyPos.value = flyoutPlacement(a, { w: box.width, h: box.height }, { w: window.innerWidth, h: window.innerHeight });
  if (focusFirst) {
    await nextTick();
    fly.querySelector<HTMLButtonElement>(".context-menu-row:not(:disabled)")?.focus();
  }
}

function closeSub(refocusRow = false) {
  clearTimer();
  const id = openId.value;
  openId.value = null;
  flyPos.value = null;
  if (refocusRow && id) rowFor(id)?.focus();
}

function onRowEnter(item: ContextMenuItem, e: MouseEvent) {
  const cur = { x: e.clientX, y: e.clientY };
  clearTimer();
  if (item.children?.length && !item.disabled) {
    if (openId.value === item.id) return;
    timer = setTimeout(() => void openSub(item, false), openId.value ? 0 : HOVER_OPEN_MS);
    return;
  }
  if (!openId.value) return;
  // Moving diagonally toward the open submenu keeps it; a real change of row closes it.
  const fly = flyRef.value;
  const side = flyPos.value?.side ?? "right";
  if (fly && prevPoint && inSafeTriangle(prevPoint, cur, fly.getBoundingClientRect(), side)) {
    timer = setTimeout(() => closeSub(), SAFE_MS);
  } else {
    closeSub();
  }
}

function onListMove(e: MouseEvent) {
  prevPoint = lastPoint ?? { x: e.clientX, y: e.clientY };
  lastPoint = { x: e.clientX, y: e.clientY };
}

function onFlyEnter() {
  // The pointer reached the submenu: whatever close was pending is cancelled.
  clearTimer();
}

function activate(item: ContextMenuItem) {
  if (item.disabled) return;
  if (item.children?.length) {
    void openSub(item, true);
    return;
  }
  emit("pick", item);
}

function onKeydown(e: KeyboardEvent) {
  const buttons = rowButtons();
  const at = buttons.indexOf(document.activeElement as HTMLButtonElement);
  const item = at >= 0 ? props.items.find((i) => i.id === buttons[at].dataset.itemId) : undefined;
  const stop = () => {
    e.preventDefault();
    e.stopPropagation();
  };
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    stop();
    if (!buttons.length) return;
    const step = e.key === "ArrowDown" ? 1 : -1;
    const next = at < 0 ? (step > 0 ? 0 : buttons.length - 1) : (at + step + buttons.length) % buttons.length;
    // Moving to another row closes a submenu opened from this level.
    if (openId.value && buttons[next].dataset.itemId !== openId.value) closeSub();
    buttons[next].focus();
  } else if (e.key === "ArrowRight" && item?.children?.length) {
    stop();
    void openSub(item, true);
  } else if (e.key === "Enter" || e.key === " ") {
    if (!item) return;
    stop();
    activate(item);
  } else if (e.key === "ArrowLeft" && (props.depth ?? 0) > 0) {
    stop();
    emit("closeSelf");
  } else if (e.key === "Escape") {
    stop();
    if ((props.depth ?? 0) > 0) emit("closeSelf");
    else emit("closeAll");
  } else if (e.key === "Tab") {
    stop();
  }
}

defineExpose({ focusFirst: () => rowButtons()[0]?.focus(), closeSub });

// ─── Classes ───
const ROW =
  "context-menu-row context-menu-item ao:flex ao:items-center ao:gap-[10px] ao:px-[10px] ao:py-[6px] ao:border-0 ao:rounded-[12px] ao:[font-family:inherit] ao:text-xs ao:font-medium ao:text-left ao:transition-colors ao:cursor-pointer ao:hover:not-disabled:bg-primary ao:hover:not-disabled:text-white ao:focus-visible:bg-primary ao:focus-visible:text-white ao:focus:outline-none ao:disabled:opacity-50 ao:disabled:cursor-default";
const ROW_REST = "ao:bg-transparent ao:text-foreground";
const ROW_OPEN = "is-open ao:bg-primary ao:text-white";
// Blue row (hover, keyboard focus, open submenu): the icons and the shortcut turn white too.
const ON_BLUE =
  "ao:[.context-menu-item:hover:not(:disabled)_&]:text-white/90 ao:[.context-menu-item:focus-visible_&]:text-white/90 ao:[.context-menu-item.is-open_&]:text-white/90";
const ICON = `ao:text-muted-foreground ${ON_BLUE}`;
</script>

<template>
  <div ref="listRef" class="context-menu-list ao:flex ao:flex-col ao:gap-[2px]" role="presentation" @keydown="onKeydown" @mousemove="onListMove">
    <template v-for="item in items" :key="item.id">
      <div v-if="item.separatorBefore" class="ao:h-px ao:my-[2px] ao:bg-border/60" role="separator"></div>
      <button
        type="button"
        :role="item.checked === undefined ? 'menuitem' : 'menuitemcheckbox'"
        :aria-checked="item.checked"
        :class="[ROW, openId === item.id ? ROW_OPEN : ROW_REST]"
        :data-item-id="item.id"
        :data-action="item.id"
        :disabled="item.disabled"
        :aria-disabled="item.disabled ? 'true' : undefined"
        :data-checked="item.checked === undefined ? undefined : String(item.checked)"
        :title="item.hint"
        :aria-haspopup="item.children?.length ? 'menu' : undefined"
        :aria-expanded="item.children?.length ? openId === item.id : undefined"
        @mouseenter="onRowEnter(item, $event)"
        @click="activate(item)"
      >
        <span class="ctx-icon ao:w-[15px] ao:h-[15px] ao:shrink-0 ao:inline-flex ao:items-center ao:justify-center">
          <Icon v-if="item.checked" icon="mdi:check" width="15" :class="ICON" />
          <Icon v-else-if="item.icon" :icon="item.icon" width="15" :class="ICON" />
        </span>
        <span class="ctx-label ao:flex-1 ao:whitespace-nowrap">{{ item.label }}</span>
        <span v-if="item.shortcut" class="ctx-shortcut ao:ms-[16px] ao:text-[12px] ao:leading-[16px] ao:font-mono" :class="ICON">{{ item.shortcut }}</span>
        <Icon v-if="item.children?.length" icon="mdi:chevron-right" width="15" class="ao:ms-[8px] ao:shrink-0 ao:[[dir=rtl]_&]:rotate-180" :class="ICON" />
      </button>
      <Teleport v-if="item.children?.length && openId === item.id" to="body">
        <div
          :ref="setFly"
          role="menu"
          data-ctx-submenu
          class="ao:fixed ao:z-[100000] ao:min-w-[190px] ao:p-[6px] ao:text-xs ao:bg-card ao:border ao:border-border ao:rounded-[12px] ao:[box-shadow:0_25px_50px_-12px_rgb(0_0_0/0.25)] ao:select-none"
          :style="{ left: `${flyPos?.x ?? 0}px`, top: `${flyPos?.y ?? 0}px`, visibility: flyPos ? 'visible' : 'hidden' }"
          @mouseenter="onFlyEnter"
          @contextmenu.prevent
        >
          <ContextMenuList :items="item.children" :depth="(depth ?? 0) + 1" @pick="emit('pick', $event)" @close-self="closeSub(true)" @close-all="emit('closeAll')" />
        </div>
      </Teleport>
    </template>
  </div>
</template>
