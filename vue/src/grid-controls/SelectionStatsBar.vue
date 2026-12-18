<script setup lang="ts" generic="S extends SelectionStats = SelectionStats">
/**
 * The selection stats bar, Excel / Google Sheets style, at the right of a grid's footer: Sum,
 * Average, Count, Numerical count, Min and Max of the selected cells. A click on a stat copies its
 * value; the ⌄ menu picks which stats show. "≈" marks stats that could not read every cell.
 */
import { onBeforeUnmount, ref } from "vue";
import { HelpTip } from "../help-tip";
import { Icon } from "../icon";
import { useOfficeI18n, type OfficeMessageKey } from "../i18n";
import { SELECTION_STAT_KEYS, selectionStatText, type SelectionStatKey, type SelectionStats, type SelectionStatText } from "./gridControls";

const props = withDefaults(
  defineProps<{
    stats: S;
    shown: readonly SelectionStatKey[];
    /** The text of one stat; the default writes the counts in the UI locale (amba-office-render's `statText` fits). */
    statText?: SelectionStatText<S>;
  }>(),
  { statText: selectionStatText },
);
const emit = defineEmits<{
  /** The menu turned stat `k` on or off. */
  (e: "toggle", k: SelectionStatKey): void;
  /** A stat's value was copied to the clipboard ("≈" left out). */
  (e: "copied", text: string): void;
}>();
const { t, locale } = useOfficeI18n();

const LABELS: Record<SelectionStatKey, OfficeMessageKey> = {
  sum: "stats_sum",
  average: "stats_average",
  count: "stats_count",
  numericCount: "stats_numeric_count",
  min: "stats_min",
  max: "stats_max",
};

const menuOpen = ref(false);
const root = ref<HTMLElement | null>(null);

function items() {
  return SELECTION_STAT_KEYS.filter((k) => props.shown.includes(k))
    .map((k) => ({ k, text: props.statText(props.stats, k, locale.value) }))
    .filter((x): x is { k: SelectionStatKey; text: string } => x.text !== null);
}

async function copy(text: string) {
  const value = text.replace(/^≈/, "");
  try {
    await navigator.clipboard.writeText(value);
    emit("copied", value);
  } catch {
    // The clipboard refused; nothing to undo.
  }
}

function onDocDown(e: PointerEvent) {
  if (root.value && !root.value.contains(e.target as Node)) closeMenu();
}
function openMenu() {
  menuOpen.value = !menuOpen.value;
  if (menuOpen.value) document.addEventListener("pointerdown", onDocDown, true);
  else closeMenu();
}
function closeMenu() {
  menuOpen.value = false;
  document.removeEventListener("pointerdown", onDocDown, true);
}
onBeforeUnmount(closeMenu);
</script>

<template>
  <div
    ref="root"
    class="sel-stats ao:relative ao:flex ao:items-center ao:gap-[2px] ao:h-[32px] ao:py-0 ao:px-[6px] ao:shrink ao:min-w-0 ao:overflow-visible ao:bg-muted ao:border-t ao:border-t-border ao:text-[12px] ao:whitespace-nowrap"
    data-testid="sheet-stats"
    @pointerdown.stop
    @wheel.stop
  >
    <button
      v-for="it in items()"
      :key="it.k"
      type="button"
      class="sel-stat ao:inline-flex ao:gap-[4px] ao:items-center ao:h-[24px] ao:py-0 ao:px-[6px] ao:rounded-[5px] ao:text-muted-foreground ao:bg-transparent ao:cursor-pointer ao:hover:bg-muted"
      :data-stat="it.k"
      :title="t('stats_copy_tip')"
      @click="copy(it.text)"
    >
      <span class="sel-stat-label">{{ t(LABELS[it.k]) }}:</span>
      <span class="sel-stat-value ao:text-foreground ao:[font-variant-numeric:tabular-nums]">{{ it.text }}</span>
    </button>
    <button
      type="button"
      class="sel-stats-menu-btn ao:inline-flex ao:items-center ao:justify-center ao:w-[24px] ao:h-[24px] ao:rounded-[5px] ao:text-muted-foreground ao:hover:bg-muted"
      data-testid="sheet-stats-menu"
      :aria-label="t('stats_menu')"
      :aria-expanded="menuOpen"
      @click="openMenu"
    >
      <Icon icon="mdi:chevron-down" :size="16" />
    </button>
    <HelpTip :text="stats.approx ? t('stats_approx_tip') : t('stats_tip')" testid="sheet-stats-help" side="top" />
    <div
      v-if="menuOpen"
      class="sel-stats-menu ao:absolute ao:right-[6px] ao:bottom-[34px] ao:z-30 ao:flex ao:flex-col ao:min-w-[160px] ao:p-[4px] ao:border ao:border-border ao:rounded-[8px] ao:bg-card ao:[box-shadow:0_6px_20px_rgb(0_0_0/12%)]"
      role="menu"
    >
      <label
        v-for="k in SELECTION_STAT_KEYS"
        :key="k"
        class="sel-stats-menu-item ao:flex ao:gap-[8px] ao:items-center ao:py-[5px] ao:px-[8px] ao:rounded-[5px] ao:text-foreground ao:cursor-pointer ao:hover:bg-muted"
        role="menuitemcheckbox"
        :aria-checked="shown.includes(k)"
      >
        <input type="checkbox" :checked="shown.includes(k)" :data-stat-toggle="k" @change="emit('toggle', k)" />
        <span>{{ t(LABELS[k]) }}</span>
      </label>
    </div>
  </div>
</template>
