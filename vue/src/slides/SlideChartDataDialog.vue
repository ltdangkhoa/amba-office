<script setup lang="ts">
/**
 * "Edit chart data…": a small grid (categories down, series across) for a native chart on a
 * slide. Saved through `pptx_set_chart_data` as one undo step; a chart of another kind (combo,
 * scatter, …) is shown read-only with a note.
 */
import { computed, onMounted, ref } from "vue";
import { localeNumber } from "amba-office-render";
import { Icon } from "../icon";
import { HelpTip } from "../help-tip";
import { useSlidePort } from "./port";
import type { SlideTextKey } from "./slideMessages";
import type { SlideChartData } from "./types";

const props = defineProps<{ slide: number; shapeId: number }>();
const emit = defineEmits<{ (e: "save", data: SlideChartData): void; (e: "close"): void }>();
const port = useSlidePort<SlideTextKey>();
const { t } = port;
const { Dialog, DialogContent, DialogTitle, DialogDescription } = port.dialog;

const MAX_CATEGORIES = 50;
const MAX_SERIES = 20;

const loading = ref(true);
const editable = ref(true);
const categories = ref<string[]>([]);
const names = ref<string[]>([]);
/** Cell text, `cells[series][category]`, with the signs of the language; a number or empty. */
const cells = ref<string[][]>([]);

/** The language when the dialog opened: Vietnamese has a decimal comma, every other one a point, as in the cells of a sheet. */
const locale = port.locale();
const comma = /^vi/i.test(locale);
/** The number a text is, null for none: `1,234` is 1234, and 1.234 in Vietnamese. */
function numberOf(text: string): number | null {
  const s = text.trim();
  if (!/^[-+]?[\d.,]+(e[-+]?\d+)?$/i.test(s)) return null;
  // Thousands do not start with 0.
  const grouped = /^[-+]?0[.,]/.test(s) ? null : localeNumber(s, locale);
  const n = Number(grouped ?? (comma ? s.replace(",", ".") : s));
  return Number.isFinite(n) ? n : null;
}
const isInvalid = (text: string) => text.trim() !== "" && numberOf(text) === null;
const invalid = computed(() => cells.value.some((col) => col.some(isInvalid)));
const canSave = computed(() => editable.value && !invalid.value && categories.value.length > 0 && names.value.length > 0);

onMounted(async () => {
  try {
    const r = await port.host()?.chartData(props.slide, props.shapeId);
    if (!r) throw new Error("no file");
    editable.value = r.editable;
    categories.value = [...r.data.categories];
    names.value = r.data.series.map((s) => s.name);
    cells.value = r.data.series.map((s) => s.values.map((v) => (v === null ? "" : comma ? String(v).replace(".", ",") : String(v))));
  } catch {
    editable.value = false;
  } finally {
    loading.value = false;
  }
});

function addRow() {
  if (categories.value.length >= MAX_CATEGORIES) return;
  categories.value.push(t("slides_chart_category", { n: categories.value.length + 1 }));
  for (const col of cells.value) col.push("");
}
function removeRow(i: number) {
  if (categories.value.length <= 1) return;
  categories.value.splice(i, 1);
  for (const col of cells.value) col.splice(i, 1);
}
function addSeries() {
  if (names.value.length >= MAX_SERIES) return;
  names.value.push(t("slides_chart_series", { n: names.value.length + 1 }));
  cells.value.push(categories.value.map(() => ""));
}
function removeSeries(i: number) {
  if (names.value.length <= 1) return;
  names.value.splice(i, 1);
  cells.value.splice(i, 1);
}

function save() {
  if (!canSave.value) return;
  emit("save", {
    categories: [...categories.value],
    series: names.value.map((name, s) => ({
      name,
      values: cells.value[s].map(numberOf),
    })),
  });
}
</script>

<template>
  <Dialog :open="true" @update:open="!$event && emit('close')">
    <DialogContent class="ao:max-w-xl!" data-testid="slides-chart-data">
      <DialogTitle class="ao:text-[0.90625rem]/[1.35rem]! ao:font-semibold! ao:flex! ao:items-center! ao:gap-1!">
        {{ t("slides_chart_data_title") }}
        <HelpTip :text="t('slides_chart_data_tip')" side="bottom" />
      </DialogTitle>
      <DialogDescription class="ao:sr-only!">{{ t("slides_chart_data_title") }}</DialogDescription>
      <p v-if="!loading && !editable" class="ao:text-xs ao:text-muted-foreground ao:m-0" data-testid="slides-chart-data-readonly">{{ t("slides_chart_data_readonly") }}</p>
      <div v-else-if="!loading" class="scd-scroll">
        <table class="scd-table">
          <thead>
            <tr>
              <th />
              <th v-for="(_, s) in names" :key="s">
                <div class="scd-head">
                  <input v-model="names[s]" class="scd-input" :aria-label="t('slides_chart_series', { n: s + 1 })" :data-testid="`slides-chart-series-${s}`" />
                  <button v-if="names.length > 1" type="button" class="scd-x" :aria-label="t('close')" @click="removeSeries(s)">
                    <Icon icon="mdi:close" width="12" />
                  </button>
                </div>
              </th>
              <th>
                <button type="button" class="scd-add" :title="t('slides_chart_add_series')" :aria-label="t('slides_chart_add_series')" :disabled="names.length >= MAX_SERIES" data-testid="slides-chart-add-series" @click="addSeries">
                  <Icon icon="mdi:plus" width="14" />
                </button>
              </th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="(_, r) in categories" :key="r">
              <th>
                <div class="scd-head">
                  <input v-model="categories[r]" class="scd-input" :aria-label="t('slides_chart_category', { n: r + 1 })" :data-testid="`slides-chart-cat-${r}`" />
                </div>
              </th>
              <td v-for="(_, s) in names" :key="s">
                <input v-model="cells[s][r]" class="scd-input scd-num" inputmode="decimal" :aria-invalid="isInvalid(cells[s][r]) || undefined" :data-testid="`slides-chart-cell-${s}-${r}`" />
              </td>
              <td>
                <button v-if="categories.length > 1" type="button" class="scd-x" :aria-label="t('close')" @click="removeRow(r)">
                  <Icon icon="mdi:close" width="12" />
                </button>
              </td>
            </tr>
          </tbody>
        </table>
        <button type="button" class="scd-add scd-add-row" :disabled="categories.length >= MAX_CATEGORIES" data-testid="slides-chart-add-row" @click="addRow">
          <Icon icon="mdi:plus" width="14" />
          {{ t("slides_chart_add_row") }}
        </button>
        <p v-if="invalid" class="ao:text-xs ao:m-0 scd-warn" data-testid="slides-chart-invalid">{{ t("slides_chart_invalid") }}</p>
      </div>
      <div class="ao:flex ao:justify-end ao:gap-2">
        <button type="button" class="scd-btn" data-testid="slides-chart-cancel" @click="emit('close')">{{ t("btn_cancel") }}</button>
        <button type="button" class="scd-btn primary" :disabled="!canSave" data-testid="slides-chart-save" @click="save">{{ t("file_save_btn") }}</button>
      </div>
    </DialogContent>
  </Dialog>
</template>

<style scoped>
.scd-scroll {
  max-height: 360px;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.scd-table {
  border-collapse: separate;
  border-spacing: 3px;
  font-size: 12px;
}

.scd-head {
  display: flex;
  align-items: center;
  gap: 2px;
}

.scd-input {
  width: 100%;
  min-width: 72px;
  padding: 3px 6px;
  border: 1px solid var(--ao-color-border);
  border-radius: 6px;
  background: var(--ao-color-muted);
  color: var(--ao-color-foreground);
  font-size: 12px;
}

.scd-num {
  text-align: right;
  font-variant-numeric: tabular-nums;
}

.scd-num[aria-invalid] {
  border-color: var(--ao-color-warning-strong);
}

.scd-x,
.scd-add {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 6px;
  border-radius: 6px;
  color: var(--ao-color-muted-foreground);
}

.scd-x:hover,
.scd-add:hover {
  color: var(--ao-color-foreground);
  background: var(--ao-color-muted);
}

.scd-x:disabled,
.scd-add:disabled {
  opacity: 0.4;
  pointer-events: none;
}

.scd-add-row {
  align-self: flex-start;
}

.scd-warn {
  color: var(--ao-color-warning-strong);
}

.scd-btn {
  padding: 4px 12px;
  border: 1px solid var(--ao-color-border);
  border-radius: 6px;
  font-size: 12px;
}

.scd-btn.primary {
  background: var(--ao-color-primary);
  border-color: var(--ao-color-primary);
  color: #fff;
}

.scd-btn:disabled {
  opacity: 0.4;
  pointer-events: none;
}
</style>
