<script setup lang="ts">
/**
 * "Insert" on the slide toolbar: a picture (opens the host's picture picker), a
 * table (a rows × columns grid, up to 10 × 8) and a chart (column, bar, line, pie). It only
 * says what the user chose; `useSlideInsert` writes it.
 */
import { onBeforeUnmount, ref, watch } from "vue";
import { Icon } from "../icon";
import { HelpTip } from "../help-tip";
import { useSlidePort } from "./port";
import type { SlideTextKey } from "./slideMessages";
import type { SlideChartKind } from "./types";
import { TABLE_COLS, TABLE_ROWS } from "./useSlideInsert";

defineProps<{ disabled?: boolean }>();
const emit = defineEmits<{
  (e: "picture"): void;
  (e: "table", rows: number, cols: number): void;
  (e: "chart", kind: SlideChartKind): void;
}>();
const { t, PicturePicker } = useSlidePort<SlideTextKey>();

const CHARTS: { kind: SlideChartKind; icon: string }[] = [
  { kind: "column", icon: "mdi:chart-bar" },
  { kind: "bar", icon: "mdi:chart-gantt" },
  { kind: "line", icon: "mdi:chart-line" },
  { kind: "pie", icon: "mdi:chart-pie" },
];

const open = ref(false);
const rootRef = ref<HTMLElement | null>(null);
const hover = ref({ rows: 0, cols: 0 });

function onOutside(e: PointerEvent) {
  if (rootRef.value && !rootRef.value.contains(e.target as Node)) open.value = false;
}
watch(open, (v) => {
  hover.value = { rows: 0, cols: 0 };
  if (v) window.addEventListener("pointerdown", onOutside, true);
  else window.removeEventListener("pointerdown", onOutside, true);
});
onBeforeUnmount(() => window.removeEventListener("pointerdown", onOutside, true));

function pickPicture() {
  open.value = false;
  emit("picture");
}
function pickTable(rows: number, cols: number) {
  open.value = false;
  emit("table", rows, cols);
}
function pickChart(kind: SlideChartKind) {
  open.value = false;
  emit("chart", kind);
}
</script>

<template>
  <span ref="rootRef" class="sim-wrap" @keydown.escape.stop="open = false">
    <button
      type="button"
      class="sim-btn"
      :class="{ active: open }"
      :title="t('slides_insert')"
      :aria-label="t('slides_insert')"
      :aria-expanded="open"
      :disabled="disabled"
      data-testid="slides-insert"
      @click="open = !open"
    >
      <Icon icon="mdi:shape-plus-outline" width="16" />
      <Icon icon="mdi:chevron-down" width="12" />
    </button>
    <div v-if="open" class="sim-menu" role="menu" data-testid="slides-insert-menu">
      <button v-if="PicturePicker" type="button" class="sim-row" role="menuitem" data-testid="slides-insert-picture" @click="pickPicture">
        <Icon icon="mdi:image-plus-outline" width="15" />
        {{ t("slides_insert_picture") }}
      </button>
      <div class="sim-label">
        <Icon icon="mdi:table-plus" width="15" />
        {{ t("slides_insert_table") }}
        <span class="sim-size" data-testid="slides-insert-table-size">{{ hover.rows ? `${hover.rows} × ${hover.cols}` : "" }}</span>
        <HelpTip :text="t('slides_insert_table_tip')" side="bottom" />
      </div>
      <div class="sim-grid" data-testid="slides-insert-table-grid" @pointerleave="hover = { rows: 0, cols: 0 }">
        <template v-for="r in TABLE_ROWS" :key="r">
          <button
            v-for="c in TABLE_COLS"
            :key="`${r}-${c}`"
            type="button"
            class="sim-cell"
            :class="{ on: r <= hover.rows && c <= hover.cols }"
            :aria-label="`${r} × ${c}`"
            :data-testid="`slides-insert-table-${r}x${c}`"
            @pointerenter="hover = { rows: r, cols: c }"
            @click="pickTable(r, c)"
          />
        </template>
      </div>
      <div class="sim-label">
        <Icon icon="mdi:chart-box-plus-outline" width="15" />
        {{ t("slides_insert_chart") }}
        <HelpTip :text="t('slides_insert_chart_tip')" side="bottom" />
      </div>
      <div class="sim-charts">
        <button
          v-for="c in CHARTS"
          :key="c.kind"
          type="button"
          class="sim-chart"
          :title="t(`slides_chart_${c.kind}` as const)"
          :aria-label="t(`slides_chart_${c.kind}` as const)"
          :data-testid="`slides-insert-chart-${c.kind}`"
          @click="pickChart(c.kind)"
        >
          <Icon :icon="c.icon" width="20" />
        </button>
      </div>
    </div>
  </span>
</template>

<style scoped>
.sim-wrap {
  position: relative;
  display: inline-flex;
  align-items: center;
}

.sim-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 1px;
  height: 28px;
  padding: 0 4px;
  border-radius: 6px;
  color: var(--ao-color-muted-foreground);
}

.sim-btn:hover, .sim-btn.active {
  color: var(--ao-color-foreground);
  background: var(--ao-color-muted);
}

.sim-btn:disabled {
  opacity: 0.4;
  pointer-events: none;
}

.sim-menu {
  position: absolute;
  top: 100%;
  right: 0;
  z-index: 20;
  margin-top: 4px;
  width: 220px;
  padding: 6px;
  border: 1px solid var(--ao-color-border);
  border-radius: 8px;
  background: var(--ao-color-card);
  color: var(--ao-color-foreground);
  box-shadow: 0 10px 30px rgba(0, 0, 0, 0.12);
  font-size: 12px;
}

[data-theme=dark] .sim-menu,
.dark .sim-menu {
  box-shadow: 0 10px 30px rgba(0, 0, 0, 0.5);
}

.sim-row,
.sim-label {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  padding: 5px 6px;
  border-radius: 6px;
  text-align: left;
}

.sim-row:hover {
  background: var(--ao-color-muted);
}

.sim-label {
  color: var(--ao-color-muted-foreground);
  margin-top: 2px;
}

.sim-size {
  margin-left: auto;
  font-variant-numeric: tabular-nums;
  color: var(--ao-color-foreground);
}

.sim-grid {
  display: grid;
  grid-template-columns: repeat(8, 1fr);
  gap: 2px;
  padding: 2px 6px 6px;
}

.sim-cell {
  aspect-ratio: 1;
  border: 1px solid var(--ao-color-border);
  border-radius: 2px;
  background: var(--ao-color-muted);
}

.sim-cell.on {
  background: var(--ao-color-primary);
  border-color: var(--ao-color-primary);
}

.sim-charts {
  display: flex;
  gap: 4px;
  padding: 2px 6px 4px;
}

.sim-chart {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: 1;
  height: 32px;
  border-radius: 6px;
  color: var(--ao-color-muted-foreground);
}

.sim-chart:hover {
  color: var(--ao-color-foreground);
  background: var(--ao-color-muted);
}
</style>
