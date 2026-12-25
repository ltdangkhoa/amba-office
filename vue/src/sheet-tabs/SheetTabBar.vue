<script setup lang="ts">
/**
 * A spreadsheet grid's sheet tab bar, Excel / Google Sheets style: one slim row with "+" (new
 * sheet after the active one), the sheet list (every sheet, hidden ones marked), then the tabs.
 * The active tab is raised onto the grid edge; tab colours show as a thin bar. Many tabs scroll
 * sideways with the wheel or trackpad and the ‹ › buttons, never with a visible scrollbar.
 * Double-click renames in place (Enter saves, Esc cancels, the host's name rules shown inline); a
 * drag moves a tab (drop line); right-click asks the host for the menu (`requestContextMenu`)
 * with insert, rename, duplicate, delete, move, hide, unhide and tab colour. While another writer
 * has the file the bar is read-only.
 *
 * The bar swallows its pointer and wheel events, so a click meant for a tab never reaches the
 * grid's scrollbar and never scrolls the grid. A wheel inside an open panel (the sheet list)
 * scrolls that panel.
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useId, watch } from "vue";
import { HelpTip } from "../help-tip";
import { Icon } from "../icon";
import { useOfficeI18n } from "../i18n";
import SheetTabPopover from "./SheetTabPopover.vue";
import { SHEET_NAME_MAX, type SheetPanel, type SheetTabMenuItem, type SheetTabMenuRequest, type SheetTabsPort } from "./sheetTabs";

const props = defineProps<{
  model: SheetTabsPort;
  /** A tab click leaves the focus where it is (a formula editor). */
  holdFocus?: boolean;
  /** The [?] text while the bar is read-only; defaults to the package's. */
  busyTip?: string;
}>();

const emit = defineEmits<{
  (e: "requestContextMenu", payload: SheetTabMenuRequest): void;
  (e: "focusGrid"): void;
}>();

const { t } = useOfficeI18n();
const m = props.model;

const strip = ref<HTMLElement | null>(null);
const overflow = ref(false);
const atStart = ref(true);
const atEnd = ref(true);
const panel = ref<SheetPanel | null>(null);
/**
 * The rename box. `sent`: its name is on the way to the file; `refused`: the name the file did not
 * take. `mark`: the file the sheet was picked in (`sheetsMark`); `lost`: nobody can say any more
 * which sheet that is, so the name is only there to copy, or to give to a tab picked anew.
 */
const renaming = ref<{ name: string; draft: string; mark?: string; sent?: boolean; refused?: string; lost?: boolean } | null>(null);
let renameInput: HTMLInputElement | null = null;
const setRenameInput = (el: unknown) => (renameInput = el instanceof HTMLInputElement ? el : null);
const editable = computed(() => m.editable());
const shown = computed(() => editable.value || m.names.value.length > 1);

/** The box belongs to no tab: its name is there to read and copy. */
const lostId = `sheet-rename-lost-${useId()}`;
const renameLost = computed(() => !!renaming.value?.lost && !renaming.value.sent);

/**
 * Lets the box go from its tab when the sheet it was opened for is gone, or when another writer
 * changed the file: the tab of that name may be another sheet then. It does not find back by itself.
 */
function checkSheet() {
  const r = renaming.value;
  if (!r || r.sent || r.lost) return;
  if (r.mark === m.sheetsMark?.() && m.visible.value.some((s) => s.name === r.name)) return;
  if (r.draft === r.name) return void (renaming.value = null);
  const focused = !!renameInput && document.activeElement === renameInput;
  r.lost = true;
  if (focused) void nextTick(() => renameInput?.focus());
}

const renameProblem = computed(() => {
  const r = renaming.value;
  if (!r || r.sent || renameLost.value || r.draft === r.name) return null;
  return m.nameProblem(r.draft, m.names.value.filter((n) => n !== r.name));
});

// A host that closes the file asks for the name, or keeps it.
watch(
  () => (renaming.value && renaming.value.draft !== renaming.value.name ? { sheet: renaming.value.name, name: renaming.value.draft } : null),
  (now, was) => (now?.sheet === was?.sheet && now?.name === was?.name ? undefined : m.holdName?.(now)),
  { flush: "sync" },
);
watch(() => m.fileKey?.(), () => (renaming.value = null), { flush: "sync" });
watch(() => [m.sheetsMark?.(), m.visible.value, renaming.value?.sent], checkSheet, { flush: "sync" });

// ─── Overflow and scrolling (the strip only; never the grid) ───
function measure() {
  const el = strip.value;
  if (!el) return;
  overflow.value = el.scrollWidth > el.clientWidth + 1;
  atStart.value = el.scrollLeft <= 0;
  atEnd.value = el.scrollLeft + el.clientWidth >= el.scrollWidth - 1;
}

function scrollStrip(by: number) {
  const el = strip.value;
  if (!el) return;
  el.scrollLeft = Math.max(0, Math.min(el.scrollWidth - el.clientWidth, el.scrollLeft + by));
  measure();
}

function onWheel(e: WheelEvent) {
  // The sheet list, rename and colour panels open inside the bar: a wheel there scrolls the
  // panel itself (a workbook with many sheets), so it is neither taken nor turned sideways.
  if (e.target instanceof Element && e.target.closest("[data-testid='sheet-panel']")) return;
  e.preventDefault();
  scrollStrip(Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY);
}

function arrow(dir: -1 | 1) {
  scrollStrip(dir * Math.max(80, (strip.value?.clientWidth ?? 0) * 0.7));
}

function tabEl(name: string): HTMLElement | null {
  return Array.from(strip.value?.querySelectorAll<HTMLElement>("[data-sheet]") ?? []).find((el) => el.dataset.sheet === name) ?? null;
}

/** Scrolls the strip so the active tab is in view. */
function reveal() {
  const el = strip.value;
  const tab = m.activeName.value === undefined ? null : tabEl(m.activeName.value);
  if (!el || !tab) return measure();
  if (tab.offsetLeft < el.scrollLeft) el.scrollLeft = tab.offsetLeft;
  else if (tab.offsetLeft + tab.offsetWidth > el.scrollLeft + el.clientWidth) el.scrollLeft = tab.offsetLeft + tab.offsetWidth - el.clientWidth;
  measure();
}

let resize: ResizeObserver | null = null;
/** The bar goes away: a box that loses the focus with it sends nothing, the host has its name. */
let gone = false;
onMounted(() => {
  if (typeof ResizeObserver !== "undefined" && strip.value) {
    resize = new ResizeObserver(() => measure());
    resize.observe(strip.value);
  }
  void nextTick(reveal);
});
onBeforeUnmount(() => {
  gone = true;
  resize?.disconnect();
  window.removeEventListener("pointermove", onDragMove);
  window.removeEventListener("pointerup", onDragEnd);
});
watch(() => [m.activeName.value, m.visible.value.map((s) => s.name).join("\u0000")], () => void nextTick(reveal));

// ─── Selecting and renaming ───
let dragged = false;
function select(name: string) {
  if (dragged || (renaming.value && document.activeElement === renameInput)) return;
  panel.value = null;
  m.select(name);
  emit("focusGrid");
}

function startRename(name: string) {
  if (!m.canEdit.value) return;
  panel.value = null;
  const r = renaming.value;
  // A name whose sheet is not known any more goes to the tab picked now. Only Enter sends it.
  if (r?.lost && !r.sent) renaming.value = { name, draft: r.draft, mark: m.sheetsMark?.(), refused: r.draft };
  // A name the file did not take is not dropped for the next one: its box comes first.
  else if (r?.refused === undefined && !r?.sent) renaming.value = { name, draft: name, mark: m.sheetsMark?.() };
  void nextTick(() => {
    renameInput?.focus();
    renameInput?.select();
  });
}

async function commitRename(onBlur = false) {
  if (gone) return;
  // Asked again right before the write: what the file is now, not what was last drawn.
  checkSheet();
  const r = renaming.value;
  if (!r || r.sent || r.lost) return;
  if (renameProblem.value) {
    if (onBlur && r.refused === undefined) renaming.value = null;
    return;
  }
  // Only the user sends a refused name again.
  if (onBlur && r.draft === r.refused) return;
  if (r.draft === r.name) {
    renaming.value = null;
    emit("focusGrid");
    return;
  }
  r.sent = true;
  emit("focusGrid");
  let ok: unknown = false;
  try {
    ok = await m.rename(r.name, r.draft);
  } finally {
    if (ok === false) {
      r.refused = r.draft;
      r.sent = false;
    } else if (renaming.value === r) {
      renaming.value = null;
      // The bar may be gone, and its watchers with it.
      if (gone) m.holdName?.(null);
    }
  }
}

function cancelRename() {
  renaming.value = null;
  emit("focusGrid");
}

// ─── Actions ───
function add() {
  panel.value = null;
  void m.add();
}

async function askDelete(name: string) {
  if (m.visible.value.length <= 1 && m.visible.value.some((s) => s.name === name)) return m.notice("deleteLast");
  panel.value = { kind: "delete", sheet: name, refs: null };
  const r = await m.refErrorsIfDeleted(name);
  const p = panel.value;
  if (p?.kind !== "delete" || p.sheet !== name) return;
  // A refusal the host shows itself (e.g. a format that cannot save the change) closes the panel.
  if ("refused" in r && m.takeRefusal?.(r.refused)) {
    panel.value = null;
    return;
  }
  panel.value = "refused" in r ? { ...p, refs: 0, refused: r.refused } : { ...p, refs: r.count };
}

function hide(name: string) {
  if (m.offReason("hide")) return;
  if (m.visible.value.length <= 1) return m.notice("hideLast");
  void m.hide(name);
}

function moveBy(name: string, dir: -1 | 1) {
  const to = m.neighbourPosition(name, dir);
  if (to !== null) void m.move(name, to);
}

function onPanel(kind: "select" | "unhide" | "color" | "delete", a: string, b?: string | null) {
  panel.value = null;
  if (kind === "select") m.select(a);
  else if (kind === "unhide") void (m.offReason("hide") || m.unhide(a));
  else if (kind === "color") void (m.offReason("color") || m.setColor(a, b ?? null));
  else void m.remove(a);
  emit("focusGrid");
}

function menuItems(name: string): SheetTabMenuItem[] {
  const disabled = !m.canEdit.value;
  const [hideOff, colorOff] = [m.offReason("hide"), m.offReason("color")];
  const left = m.neighbourPosition(name, -1);
  const right = m.neighbourPosition(name, 1);
  const items: SheetTabMenuItem[] = [
    { id: "sheet-insert", label: t("sheet_menu_insert"), icon: "mdi:plus", disabled, run: () => void m.insertAfter(name) },
    { id: "sheet-rename", label: t("sheet_menu_rename"), icon: "mdi:rename-outline", disabled, run: () => startRename(name) },
    { id: "sheet-duplicate", label: t("sheet_menu_duplicate"), icon: "mdi:content-duplicate", disabled, run: () => void m.duplicate(name) },
    { id: "sheet-delete", label: t("sheet_menu_delete"), icon: "mdi:delete-outline", disabled: disabled || m.visible.value.length <= 1, run: () => void askDelete(name) },
    { id: "sheet-move-left", label: t("sheet_menu_move_left"), icon: "mdi:arrow-left", disabled: disabled || left === null, run: () => moveBy(name, -1) },
    { id: "sheet-move-right", label: t("sheet_menu_move_right"), icon: "mdi:arrow-right", disabled: disabled || right === null, run: () => moveBy(name, 1) },
    { id: "sheet-hide", label: t("sheet_menu_hide"), icon: "mdi:eye-off-outline", disabled: disabled || m.visible.value.length <= 1 || !!hideOff, hint: hideOff, run: () => hide(name) },
  ];
  if (m.hidden.value.length) items.push({ id: "sheet-unhide", label: t("sheet_menu_unhide"), icon: "mdi:eye-outline", disabled: disabled || !!hideOff, hint: hideOff, run: () => (panel.value = { kind: "unhide" }) });
  items.push({ id: "sheet-color", label: t("sheet_menu_color"), icon: "mdi:palette-outline", disabled: disabled || !!colorOff, hint: colorOff, run: () => (panel.value = { kind: "color", sheet: name }) });
  return items;
}

function onContextMenu(e: MouseEvent, name: string) {
  e.preventDefault();
  if (!editable.value || renaming.value) return;
  if (name !== m.activeName.value) m.select(name);
  emit("requestContextMenu", { x: e.clientX, y: e.clientY, sheet: name, items: menuItems(name) });
}

// ─── Dragging a tab (pointer events; a drop line shows where it lands) ───
const DRAG_PX = 5;
let press: { name: string; x: number; id: number } | null = null;
const drop = ref<{ name: string; slot: number; left: number } | null>(null);

function onTabPointerDown(e: PointerEvent, name: string) {
  if (e.button !== 0 || renaming.value) return;
  dragged = false;
  press = { name, x: e.clientX, id: e.pointerId };
  window.addEventListener("pointermove", onDragMove);
  window.addEventListener("pointerup", onDragEnd);
}

/** The visible slot (0..n, before that tab) under client x, and its line position. */
function slotAt(x: number): { slot: number; left: number } {
  const tabs = m.visible.value.map((s) => tabEl(s.name)).filter((el): el is HTMLElement => !!el);
  for (let i = 0; i < tabs.length; i++) {
    const r = tabs[i].getBoundingClientRect();
    if (x < r.left + r.width / 2) return { slot: i, left: tabs[i].offsetLeft };
  }
  const last = tabs[tabs.length - 1];
  return { slot: tabs.length, left: last ? last.offsetLeft + last.offsetWidth : 0 };
}

function onDragMove(e: PointerEvent) {
  if (!press || e.pointerId !== press.id) return;
  if (!drop.value && Math.abs(e.clientX - press.x) < DRAG_PX) return;
  if (!m.canEdit.value) return;
  dragged = true;
  drop.value = { name: press.name, ...slotAt(e.clientX) };
}

function onDragEnd() {
  window.removeEventListener("pointermove", onDragMove);
  window.removeEventListener("pointerup", onDragEnd);
  const d = drop.value;
  press = null;
  drop.value = null;
  // The click that follows the release must not select (it already is) or rename.
  setTimeout(() => (dragged = false), 0);
  if (!d) return;
  const vis = m.visible.value.map((s) => s.name);
  const from = m.position(d.name);
  const own = vis.indexOf(d.name);
  if (d.slot === own || d.slot === own + 1) return;
  const target = d.slot < vis.length ? m.position(vis[d.slot]) : m.position(vis[vis.length - 1]) + 1;
  void m.move(d.name, from < target ? target - 1 : target);
}

// The tab bar keeps the grid's scroll and the formula editor's focus.
function onBarMouseDown(e: MouseEvent) {
  if (props.holdFocus && !(e.target instanceof HTMLInputElement)) e.preventDefault();
}

defineExpose({ measure, arrow, panel, renaming, startRename, askDelete });

// ─── Classes ───
const BTN =
  "ao:inline-flex ao:items-center ao:justify-center ao:h-[26px] ao:shrink-0 ao:mt-[4px] ao:rounded-[5px] ao:cursor-pointer ao:disabled:opacity-35 ao:disabled:cursor-default";
const BTN_OFF = "ao:bg-transparent ao:text-muted-foreground ao:hover:not-disabled:bg-card ao:hover:not-disabled:text-foreground";
const BTN_ON = "on ao:bg-card ao:text-foreground";
const btnClass = (name: "sheet-tabbar-btn" | "sheet-tabbar-arrow", on = false) => [name, BTN, name === "sheet-tabbar-arrow" ? "ao:w-[20px]" : "ao:w-[26px]", on ? BTN_ON : BTN_OFF];

const TAB = "sheet-tab ao:relative ao:flex ao:items-center ao:shrink-0 ao:max-w-[160px] ao:px-[12px] ao:rounded-b-[6px] ao:cursor-pointer ao:whitespace-nowrap";
const TAB_REST = "ao:h-[26px] ao:text-muted-foreground ao:hover:bg-card/60 ao:hover:text-foreground";
/** Raised onto the grid: the grid's surface, an accent line on top, over the band. */
const TAB_ACTIVE =
  "active ao:-mt-[4px] ao:h-[30px] ao:pt-[4px] ao:bg-card ao:text-primary ao:font-semibold ao:z-[1] ao:[box-shadow:inset_0_2px_0_var(--ao-color-primary),1px_0_0_var(--ao-color-border),-1px_0_0_var(--ao-color-border),0_1px_0_var(--ao-color-border)]";
/** A tab colour shows as a thin bar at the bottom. */
const TAB_COLORED =
  "colored ao:after:absolute ao:after:left-[8px] ao:after:right-[8px] ao:after:bottom-[2px] ao:after:h-[3px] ao:after:rounded-[2px] ao:after:bg-(--sheet-tab-color)";
const tabClass = (active: boolean, dragging: boolean, colored: boolean) => [
  TAB,
  active ? TAB_ACTIVE : TAB_REST,
  dragging && "dragging ao:opacity-55",
  colored && TAB_COLORED,
];
const INPUT =
  "sheet-tab-input ao:w-[130px] ao:h-[20px] ao:px-[4px] ao:[font-family:inherit] ao:[font-size:inherit] ao:[line-height:inherit] ao:font-medium ao:text-foreground ao:bg-background ao:border ao:rounded-[3px] ao:outline-none";
</script>

<template>
  <div
    v-if="shown"
    class="sheet-tabbar ao:relative ao:flex ao:items-start ao:gap-[2px] ao:h-[32px] ao:px-[6px] ao:bg-muted ao:border-t ao:border-t-border ao:flex-[1_1_0] ao:min-w-0 ao:select-none ao:text-[12px] ao:[&_[data-testid=sheet-tabs-help]]:mt-[6px]"
    :class="{ 'read-only': m.readOnly() }"
    data-testid="sheet-tabbar"
    @pointerdown.stop
    @mousedown="onBarMouseDown"
    @wheel.stop="onWheel"
    @keydown.esc="panel = null"
  >
    <SheetTabPopover
      v-if="panel"
      :panel="panel"
      :tabs="m.listed.value"
      :active="m.activeName.value"
      :can-edit="m.canEdit.value"
      :unhide-off="m.offReason('hide')"
      @close="panel = null"
      @select="(n: string) => onPanel('select', n)"
      @unhide="(n: string) => onPanel('unhide', n)"
      @color="(s: string, c: string | null) => onPanel('color', s, c)"
      @delete="(s: string) => onPanel('delete', s)"
    />
    <button
      v-if="editable"
      type="button"
      :class="btnClass('sheet-tabbar-btn')"
      :disabled="!m.canEdit.value"
      :title="t('sheet_tabs_add')"
      :aria-label="t('sheet_tabs_add')"
      data-testid="sheet-add"
      @click="add"
    >
      <Icon icon="mdi:plus" width="16" />
    </button>
    <button
      type="button"
      :class="btnClass('sheet-tabbar-btn', panel?.kind === 'list')"
      :title="t('sheet_tabs_list')"
      :aria-label="t('sheet_tabs_list')"
      data-testid="sheet-list-btn"
      @click="panel = panel?.kind === 'list' ? null : { kind: 'list' }"
    >
      <Icon icon="mdi:menu" width="16" />
    </button>
    <button
      v-show="overflow"
      type="button"
      :class="btnClass('sheet-tabbar-arrow')"
      :disabled="atStart"
      :aria-label="t('sheet_tabs_prev')"
      data-testid="sheet-scroll-left"
      @click="arrow(-1)"
    >
      <Icon icon="mdi:chevron-left" width="16" />
    </button>
    <div
      ref="strip"
      class="sheet-strip ao:relative ao:flex ao:items-start ao:gap-[1px] ao:h-full ao:pt-[4px] ao:min-w-0 ao:flex-auto ao:overflow-x-auto ao:overflow-y-hidden ao:[scrollbar-width:none] ao:[&::-webkit-scrollbar]:hidden"
      data-testid="sheet-strip"
      role="tablist"
      @scroll="measure"
    >
      <div
        v-for="s in m.visible.value"
        :key="s.name"
        :class="tabClass(s.name === m.activeName.value, drop?.name === s.name, !!s.tabColor)"
        :style="s.tabColor ? { '--sheet-tab-color': `#${s.tabColor}` } : undefined"
        role="tab"
        :aria-selected="s.name === m.activeName.value"
        :title="s.name"
        data-testid="sheet-tab"
        :data-sheet="s.name"
        @pointerdown="onTabPointerDown($event, s.name)"
        @click="select(s.name)"
        @dblclick="startRename(s.name)"
        @contextmenu="onContextMenu($event, s.name)"
      >
        <template v-if="renaming && !renameLost && renaming.name === s.name">
          <input
            :ref="setRenameInput"
            v-model="renaming.draft"
            :class="[INPUT, renameProblem ? 'invalid ao:border-destructive' : 'ao:border-primary']"
            :maxlength="(m.nameMax ?? SHEET_NAME_MAX) + 10"
            :aria-invalid="!!renameProblem"
            :readonly="renaming.sent"
            data-testid="sheet-rename-input"
            spellcheck="false"
            @keydown.enter.prevent="commitRename()"
            @keydown.esc.stop.prevent="cancelRename()"
            @blur="commitRename(true)"
            @click.stop
            @dblclick.stop
          />
          <span
            v-if="renameProblem"
            class="sheet-tab-problem ao:fixed ao:[transform:translateY(-34px)] ao:z-40 ao:py-[3px] ao:px-[8px] ao:text-[12px] ao:font-normal ao:whitespace-nowrap ao:text-tooltip-foreground ao:bg-tooltip ao:border ao:border-destructive ao:rounded-[5px] ao:[box-shadow:var(--ao-shadow-tooltip)] ao:pointer-events-none"
            role="alert"
            data-testid="sheet-rename-problem"
          >{{ renameProblem }}</span>
        </template>
        <span v-else class="sheet-tab-name ao:overflow-hidden ao:text-ellipsis">{{ s.name }}</span>
      </div>
      <input
        v-if="renaming && renameLost"
        :ref="setRenameInput"
        :value="renaming.draft"
        :class="[INPUT, 'ao:border-destructive']"
        :title="renaming.name"
        data-testid="sheet-rename-input"
        readonly
        :aria-describedby="lostId"
        @keydown.esc.stop.prevent="cancelRename()"
      />
      <span v-if="renaming && renameLost" :id="lostId" class="ao:mt-[7px] ao:shrink-0 ao:px-[6px] ao:text-[12px] ao:whitespace-nowrap ao:text-destructive" role="alert" data-testid="sheet-rename-lost">{{ t("sheet_rename_lost") }}</span>
      <span
        v-if="drop"
        class="sheet-drop-line ao:absolute ao:top-[2px] ao:bottom-[2px] ao:w-[2px] ao:-ml-[1px] ao:bg-primary ao:rounded-[1px] ao:z-[2] ao:pointer-events-none"
        data-testid="sheet-drop-line"
        :style="{ left: `${drop.left}px` }"
      ></span>
    </div>
    <button
      v-show="overflow"
      type="button"
      :class="btnClass('sheet-tabbar-arrow')"
      :disabled="atEnd"
      :aria-label="t('sheet_tabs_next')"
      data-testid="sheet-scroll-right"
      @click="arrow(1)"
    >
      <Icon icon="mdi:chevron-right" width="16" />
    </button>
    <span
      v-if="editable && m.readOnly()"
      class="sheet-tabbar-busy ao:mt-[7px] ao:shrink-0 ao:py-[1px] ao:px-[6px] ao:rounded-[4px] ao:text-[12px] ao:text-warning-strong ao:bg-warning-soft"
      data-testid="sheet-tabbar-busy"
    >{{ t("sheet_tabs_read_only") }}</span>
    <HelpTip v-if="editable" :text="m.readOnly() ? (busyTip ?? t('sheet_tabs_busy_tip')) : t('sheet_tabs_tip')" testid="sheet-tabs-help" side="top" />
  </div>
</template>
