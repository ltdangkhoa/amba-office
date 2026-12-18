<script setup lang="ts">
/**
 * "Create pivot from selection…": plain selects of the block's header names for rows (with a
 * date grouping of the first row field), columns, one value with its aggregate, and filters,
 * and "New sheet / This sheet at cell…". Enter creates, Esc cancels. Mount it while the host's
 * `create.dialog` is set.
 */
import { computed, nextTick, onMounted, ref } from "vue";
import { HelpTip } from "../help-tip";
import { useOfficeI18n, type OfficeMessageKey } from "../i18n";
import { pivotRangeA1, type PivotAggName, type PivotCreatePort, type PivotDateGroup } from "./pivot";

const props = defineProps<{ create: PivotCreatePort }>();
const emit = defineEmits<{
  /** The dialog closed (OK or Cancel): the host may focus its grid again. */
  (e: "done"): void;
}>();
const { t } = useOfficeI18n();
const box = ref<HTMLElement | null>(null);
const d = computed(() => props.create.dialog.value!);
const headers = computed(() => d.value.headers.filter((h) => h));
const range = computed(() => pivotRangeA1(d.value.range));
const rows = ref<string[]>(headers.value.slice(0, 1));
const group = ref<PivotDateGroup>("");
const cols = ref<string[]>([]);
const value = ref<string[]>(headers.value.slice(-1));
const agg = ref<PivotAggName>("sum");
const filters = ref<string[]>([]);
const place = ref<"new" | "here">("new");
const at = ref("");
const AGGS: Array<[PivotAggName, OfficeMessageKey]> = [
  ["sum", "pivot_agg_sum"],
  ["count", "pivot_agg_count"],
  ["average", "pivot_agg_average"],
  ["min", "pivot_agg_min"],
  ["max", "pivot_agg_max"],
];
const listSize = computed(() => Math.min(Math.max(headers.value.length, 2), 5));
const ready = computed(() => rows.value.length > 0 && value.value.length > 0 && (place.value === "new" || /^[A-Za-z]{1,3}[0-9]{1,7}$/.test(at.value.trim())));

onMounted(() => nextTick(() => box.value?.querySelector<HTMLSelectElement>("select")?.focus()));

async function submit() {
  if (!ready.value) return;
  emit("done");
  await props.create.confirm({ rows: rows.value, group: group.value, cols: cols.value, value: value.value, agg: agg.value, filters: filters.value, at: place.value === "here" ? at.value : null });
}
function cancel() {
  props.create.cancel();
  emit("done");
}
function onKey(e: KeyboardEvent) {
  e.stopPropagation();
  if (e.key === "Enter") {
    e.preventDefault();
    void submit();
  } else if (e.key === "Escape") {
    e.preventDefault();
    cancel();
  }
}

const ROW = "row ao:flex ao:items-center ao:gap-[8px]";
const LBL = "lbl ao:w-[72px] ao:flex-none";
const SELECT = "pivot-select ao:flex-1 ao:min-w-0 ao:py-[2px] ao:px-[4px] ao:text-[13px] ao:text-foreground ao:bg-card ao:border ao:border-border ao:rounded-[4px]";
const BTN = "pivot-btn ao:py-[2px] ao:px-[10px] ao:text-[12px] ao:border ao:rounded-[4px] ao:disabled:opacity-50";
</script>

<template>
  <div
    ref="box"
    class="canvas-pivot-dialog ao:absolute ao:top-[40px] ao:left-1/2 ao:[transform:translateX(-50%)] ao:z-20 ao:flex ao:flex-col ao:gap-[6px] ao:min-w-[320px] ao:py-[10px] ao:px-[12px] ao:text-[13px] ao:bg-card ao:text-foreground ao:border ao:border-border ao:rounded-[6px] ao:[box-shadow:0_6px_20px_rgb(0_0_0/18%)]"
    role="dialog"
    :aria-label="t('pivot_create_title', { range })"
    data-testid="canvas-pivot-dialog"
    @keydown="onKey"
  >
    <div class="ao:flex ao:items-center ao:gap-1 ao:font-medium">
      {{ t("pivot_create_title", { range }) }}
      <HelpTip :text="t('pivot_create_tip')" testid="canvas-pivot-help" side="bottom" />
    </div>
    <label :class="ROW">
      <span :class="LBL">{{ t("pivot_rows") }}</span>
      <select v-model="rows" multiple :size="listSize" :class="SELECT" data-testid="canvas-pivot-rows">
        <option v-for="h in headers" :key="h" :value="h">{{ h }}</option>
      </select>
    </label>
    <label :class="ROW">
      <span :class="LBL">{{ t("pivot_group") }}</span>
      <select v-model="group" :class="SELECT" data-testid="canvas-pivot-group">
        <option value="">{{ t("pivot_group_none") }}</option>
        <option value="years">{{ t("pivot_group_years") }}</option>
        <option value="quarters">{{ t("pivot_group_quarters") }}</option>
        <option value="months">{{ t("pivot_group_months") }}</option>
      </select>
      <HelpTip :text="t('pivot_group_tip')" testid="canvas-pivot-group-help" side="bottom" />
    </label>
    <label :class="ROW">
      <span :class="LBL">{{ t("pivot_cols") }}</span>
      <select v-model="cols" multiple :size="listSize" :class="SELECT" data-testid="canvas-pivot-cols">
        <option v-for="h in headers" :key="h" :value="h">{{ h }}</option>
      </select>
    </label>
    <div :class="ROW">
      <span :class="LBL">{{ t("pivot_values") }}</span>
      <select v-model="agg" :class="SELECT" data-testid="canvas-pivot-agg" :aria-label="t('pivot_values')">
        <option v-for="[a, k] in AGGS" :key="a" :value="a">{{ t(k) }}</option>
      </select>
      <select v-model="value" multiple :size="listSize" :class="SELECT" data-testid="canvas-pivot-value" :aria-label="t('pivot_values')">
        <option v-for="h in headers" :key="h" :value="h">{{ h }}</option>
      </select>
    </div>
    <label :class="ROW">
      <span :class="LBL">{{ t("pivot_filters") }}</span>
      <select v-model="filters" multiple :size="listSize" :class="SELECT" data-testid="canvas-pivot-filters">
        <option v-for="h in headers" :key="h" :value="h">{{ h }}</option>
      </select>
    </label>
    <div :class="ROW">
      <span :class="LBL">{{ t("pivot_place") }}</span>
      <label class="ao:flex ao:items-center ao:gap-1"><input v-model="place" type="radio" value="new" data-testid="canvas-pivot-new-sheet" />{{ t("pivot_place_new") }}</label>
      <label class="ao:flex ao:items-center ao:gap-1"><input v-model="place" type="radio" value="here" data-testid="canvas-pivot-here" />{{ t("pivot_place_here") }}</label>
      <input
        v-model="at"
        :disabled="place !== 'here'"
        class="pivot-cell ao:w-[64px] ao:py-[2px] ao:px-[4px] ao:text-[13px] ao:text-foreground ao:bg-card ao:border ao:border-border ao:rounded-[4px]"
        placeholder="H2"
        data-testid="canvas-pivot-at"
        @focus="place = 'here'"
      />
    </div>
    <div class="ao:flex ao:justify-end ao:gap-2 ao:pt-1">
      <button type="button" :class="[BTN, 'ao:border-border']" @click="cancel">{{ t("pivot_cancel") }}</button>
      <button type="button" :class="[BTN, 'primary ao:bg-primary ao:text-white ao:border-primary']" :disabled="!ready" data-testid="canvas-pivot-ok" @click="submit">{{ t("pivot_create_ok") }}</button>
    </div>
  </div>
</template>
