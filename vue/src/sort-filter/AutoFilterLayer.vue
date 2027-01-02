<script setup lang="ts">
/**
 * An AutoFilter in a spreadsheet grid's overlay: a ▾ button, a square about a default row high,
 * at the bottom-right corner of each header cell of the filter (a funnel on a filtered column) and the open column's popover, placed under
 * its button and kept inside the visible grid. The buttons take no focus (mousedown is
 * cancelled); the popover takes it while open. The filter itself is the host's (`filter`).
 */
import { computed } from "vue";
import { Icon } from "../icon";
import { useOfficeI18n } from "../i18n";
import FilterPopover from "./FilterPopover.vue";
import { colLetters, type AutoFilterPort, type FilterBox, type FilterIcon, type FilterRule } from "./sortFilter";

const props = defineProps<{
  filter: AutoFilterPort;
  /** The visible grid's size in pixels; the popover stays inside it. */
  viewWidth: number;
  viewHeight: number;
  /** The popover's note for a criterion the editor does not change; the package's own sentence by default. */
  otherNote?: string;
}>();
const emit = defineEmits<{
  /** The popover closed or ran an action: the host may focus its grid again. */
  (e: "done"): void;
}>();
const { t } = useOfficeI18n();
const WIDTH = 248;

/**
 * The button's side in view pixels: about the default row's height (20 px for 15 pt) less its
 * borders, as Excel and other spreadsheet apps draw it; a shorter cell gets a smaller one. The boxes are in
 * the grid's view pixels, so the host's zoom scales the button with the grid.
 */
const BUTTON = 16;

/** The button of header cell `b`: a square at the cell's bottom-right corner, whatever the row's height. */
function buttonRect(b: FilterBox): FilterBox {
  const size = Math.max(10, Math.min(BUTTON, b.height - 2, b.width - 2));
  return { left: b.left + b.width - size - 1, top: b.top + b.height - size - 1, width: size, height: size };
}

function buttonStyle(b: FilterBox) {
  const r = buttonRect(b);
  return { left: `${r.left}px`, top: `${r.top}px`, width: `${r.width}px`, height: `${r.height}px` };
}

const pop = computed(() => props.filter.popover.value);
// Under the button, its right edge on the button's.
const popStyle = computed(() => {
  const p = pop.value;
  if (!p) return {};
  const b = buttonRect(props.filter.buttons.value.find((x) => x.key === p.key)?.box ?? p.box);
  const left = Math.max(0, Math.min(b.left + b.width + 1 - WIDTH, props.viewWidth - WIDTH));
  return { left: `${left}px`, top: `${Math.min(b.top + b.height + 2, Math.max(0, props.viewHeight - 120))}px` };
});

function close() {
  props.filter.close();
  emit("done");
}
async function run(p: unknown) {
  emit("done");
  await p;
}

const BTN =
  "ff-btn ao:absolute ao:z-3 ao:flex ao:items-center ao:justify-center ao:p-0 ao:pointer-events-auto ao:cursor-pointer ao:border ao:rounded-[2px] ao:hover:bg-muted ao:hover:border-primary";
const btnClass = (filtered: boolean, open: boolean) => [
  BTN,
  { filtered, open },
  filtered ? "ao:text-primary" : "ao:text-foreground",
  open ? "ao:bg-muted ao:border-primary" : "ao:bg-card ao:border-border",
];
</script>

<template>
  <button
    v-for="b in filter.buttons.value"
    :key="b.key"
    type="button"
    :class="btnClass(b.filtered, pop?.key === b.key)"
    data-testid="canvas-filter-btn"
    :data-col="b.col"
    :data-table="b.table"
    :data-filtered="b.filtered ? '1' : '0'"
    :aria-label="t('filter_open')"
    :title="t('filter_open')"
    aria-haspopup="dialog"
    :aria-expanded="pop?.key === b.key"
    :style="buttonStyle(b.box)"
    @pointerdown.stop
    @mousedown.stop.prevent
    @dblclick.stop
    @click.stop="filter.openFor(b)"
  >
    <Icon :icon="b.filtered ? 'mdi:filter' : 'mdi:menu-down'" :width="b.filtered ? 13 : 16" />
  </button>
  <FilterPopover
    v-if="pop"
    :key="pop.key"
    :style="popStyle"
    :title="t('sort_col', { col: colLetters(pop.col + 1) })"
    :values="pop.values"
    :checked="pop.checked"
    :checked-days="pop.checkedDays"
    :blank-checked="pop.blankChecked"
    :other="pop.other"
    :other-note="otherNote"
    :filtered="pop.filtered"
    :column="pop.column"
    :rules="filter.rules"
    :colors="!!filter.applyColor"
    :draw-icon="filter.applyIcon && filter.drawIcon"
    @ok="(v: string[], blank: boolean, all: boolean, days: string[]) => run(filter.apply(v, blank, all, days))"
    @cancel="close"
    @sort="(desc: boolean) => run(filter.sortBy(desc))"
    @clear="run(filter.clear())"
    @rule="(r: FilterRule) => run(filter.applyRule(r))"
    @color="(cell: boolean, color: string) => run(filter.applyColor?.(cell, color))"
    @icon="(icon: FilterIcon) => run(filter.applyIcon?.(icon))"
  />
</template>
