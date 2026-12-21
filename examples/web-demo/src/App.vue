<script setup lang="ts">
/**
 * One workbook in a read-only grid: amba-office-render's `GridViewer` paints the cells,
 * merges, number formats and the chart; amba-office-vue draws the sheet tabs, the find bar
 * and the AutoFilter buttons over it. Everything is read from `public/data/` (see `data.ts`).
 *
 * URL parameters set a state without a click (the docs' screenshots use them):
 * `?find=North` opens the find bar with that query, `?open=filter&col=1` opens the filter
 * popover of column B, `?sheet=1` shows the second sheet.
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import {
  filterButtons,
  fitFrozen,
  GridViewer,
  layoutTableFilters,
  SheetGeometry,
  type GridFindResult,
} from "amba-office-render";
import {
  AutoFilterLayer,
  CellFindBar,
  SheetTabBar,
  type AutoFilterPort,
  type CellFindPort,
  type FilterButton,
  type FilterPopoverState,
  type SheetTabItem,
  type SheetTabsPort,
} from "amba-office-vue";
import { columnValues, fetchDrawings, fetchTile, findCells, loadDemo, type DemoSheet } from "./data";

const params = new URLSearchParams(location.search);
const host = ref<HTMLElement | null>(null);
const error = ref("");
const sheets = shallowRef<DemoSheet[]>([]);
const active = ref(0);
const selection = ref("");
const view = ref({ width: 0, height: 0, scrollLeft: 0, scrollTop: 0 });
let grid: GridViewer | null = null;

const sheet = () => sheets.value[active.value];

// ─── Sheet tabs: a read-only port (switching only) ───
const tabs = computed<SheetTabItem[]>(() => sheets.value.map((s) => ({ name: s.name, state: "visible", tabColor: null })));
const none = () => undefined;
const tabsPort: SheetTabsPort = {
  visible: tabs,
  hidden: computed(() => []),
  listed: tabs,
  names: computed(() => sheets.value.map((s) => s.name)),
  activeName: computed(() => sheets.value[active.value]?.name),
  canEdit: computed(() => false),
  editable: () => false,
  readOnly: () => false,
  select: (name) => show(sheets.value.findIndex((s) => s.name === name)),
  add: none,
  insertAfter: none,
  rename: none,
  remove: none,
  duplicate: none,
  move: none,
  hide: none,
  unhide: none,
  setColor: none,
  position: (name) => sheets.value.findIndex((s) => s.name === name),
  neighbourPosition: () => null,
  refErrorsIfDeleted: async () => ({ count: 0 }),
  offReason: () => undefined,
  nameProblem: () => null,
  notice: none,
};

// ─── Find bar ───
const findOpen = ref(false);
const query = ref("");
const found = ref<GridFindResult>({ total: 0, current: -1, loadedOnly: false });
const findInput = ref<HTMLInputElement | null>(null);
async function runFind(q: string) {
  query.value = q;
  if (!grid) return;
  if (!q) {
    grid.clearFind();
    found.value = { total: 0, current: -1, loadedOnly: false };
    return;
  }
  found.value = await grid.find(q);
}
const findPort: CellFindPort = {
  query: {
    get value() {
      return query.value;
    },
    set value(q: string) {
      void runFind(q);
    },
  },
  matches: computed(() => Array.from({ length: found.value.total })),
  index: computed(() => found.value.current),
  total: computed(() => found.value.total),
  input: findInput,
  onKey: (e) => {
    if (e.key === "Enter") (e.shiftKey ? findPort.prev : findPort.next)();
    else if (e.key === "Escape") findPort.close();
  },
  next: () => grid && (found.value = grid.findNext()),
  prev: () => grid && (found.value = grid.findPrev()),
  close: () => {
    findOpen.value = false;
    void runFind("");
  },
};
function openFind() {
  findOpen.value = true;
  void nextTick(() => findInput.value?.focus());
}

// ─── AutoFilter: buttons on the table's header row; the popover lists the column's values ───
const popover = ref<FilterPopoverState | null>(null);
const buttons = computed<FilterButton[]>(() => {
  const s = sheet();
  if (!s || view.value.width === 0) return [];
  const geo = fitFrozen(SheetGeometry.fromLayout(s.layout), view.value);
  return filterButtons(geo, view.value, layoutTableFilters(s.layout.tables));
});
function openFilter(b: FilterButton) {
  if (popover.value?.key === b.key) return (popover.value = null);
  const s = sheet();
  const table = s.layout.tables?.find((t) => t.name === b.table);
  const items = table ? columnValues(s, b.col, table.range.firstRow, table.range.lastRow) : [];
  popover.value = {
    col: b.col,
    key: b.key,
    box: b.box,
    values: { items, blank: false, truncated: false },
    checked: items,
    blankChecked: true,
    other: false,
    filtered: false,
    column: null,
  };
}
// The demo is read-only: every action closes the popover without changing the sheet.
const closeFilter = () => (popover.value = null);
const filterPort: AutoFilterPort = {
  buttons,
  popover,
  openFor: openFilter,
  close: closeFilter,
  apply: closeFilter,
  applyRule: closeFilter,
  clear: closeFilter,
  sortBy: closeFilter,
};

// ─── The grid ───
function readView() {
  const el = grid?.element;
  if (el) view.value = { width: el.clientWidth, height: el.clientHeight, scrollLeft: el.scrollLeft, scrollTop: el.scrollTop };
}

function show(index: number) {
  if (index < 0 || index >= sheets.value.length || !grid) return;
  active.value = index;
  popover.value = null;
  grid.reset(sheet().layout);
  void nextTick(readView);
}

function onKey(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
    e.preventDefault();
    openFind();
  }
}

onMounted(async () => {
  try {
    sheets.value = await loadDemo();
  } catch (e) {
    error.value = String(e);
    return;
  }
  active.value = Math.min(Number(params.get("sheet") ?? 0) || 0, sheets.value.length - 1);
  grid = new GridViewer(host.value!, {
    layout: sheet().layout,
    // The demo's sheet is small: decode on the main thread, no worker to serve.
    tileWorker: false,
    fetchTile: (rows, cols, signal) => fetchTile(sheet(), rows, cols, signal),
    fetchDrawings: async (_signal, index) => fetchDrawings(sheets.value[index] ?? sheet()),
    findCells: (q, opts) => findCells(sheet(), q, opts),
    label: sheet().name,
  });
  grid.addEventListener("selectionchange", (e) => (selection.value = (e as CustomEvent).detail.range));
  grid.element.addEventListener("scroll", readView, { passive: true });
  new ResizeObserver(readView).observe(grid.element);
  readView();
  window.addEventListener("keydown", onKey);
  // The faces were loaded before the grid existed; re-measure once the page's font set
  // settles, so the first frame's fallback widths do not stay.
  void document.fonts.ready.then(() => grid?.refresh());

  const q = params.get("find");
  if (q) {
    findOpen.value = true;
    await runFind(q);
  }
  if (params.get("open") === "filter") {
    const col = Number(params.get("col") ?? 0);
    const b = buttons.value.find((x) => x.col === col) ?? buttons.value[0];
    if (b) openFilter(b);
  }
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
  grid?.destroy();
});
</script>

<template>
  <div class="demo">
    <header class="bar">
      <strong>amba-office</strong>
      <span class="muted">GridViewer + amba-office-vue, read-only, synthetic data</span>
      <span class="spacer" />
      <span class="cell">{{ selection || "–" }}</span>
      <button type="button" @click="openFind">Find (Ctrl+F)</button>
    </header>
    <p v-if="error" class="error">{{ error }}</p>
    <div class="sheet">
      <div ref="host" class="grid" />
      <div class="overlay">
        <AutoFilterLayer :filter="filterPort" :view-width="view.width" :view-height="view.height" />
        <CellFindBar v-if="findOpen" :find="findPort" :editable="false" />
      </div>
    </div>
    <footer class="tabs"><SheetTabBar :model="tabsPort" /></footer>
  </div>
</template>

<style>
html,
body,
#app {
  height: 100%;
  margin: 0;
  font: 13px system-ui, sans-serif;
}
.demo {
  display: flex;
  flex-direction: column;
  height: 100%;
}
.bar {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 8px 12px;
  border-bottom: 1px solid #d0d7de;
}
.bar .muted {
  color: #59636e;
}
.bar .spacer {
  flex: 1;
}
.bar .cell {
  min-width: 60px;
  font-family: ui-monospace, monospace;
}
.tabs {
  display: flex;
  flex: none;
}
.error {
  color: #b42318;
  padding: 0 12px;
}
.sheet {
  position: relative;
  flex: 1;
  min-height: 0;
}
.grid {
  position: absolute;
  inset: 0;
  outline: none;
}
.overlay {
  position: absolute;
  inset: 0;
  pointer-events: none;
}
.overlay > * {
  pointer-events: auto;
}
</style>
