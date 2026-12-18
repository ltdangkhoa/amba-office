<script setup lang="ts">
/**
 * "Sort…": the column to sort by, the order, and "My data has headers" (the host's plan sets its
 * starting value, e.g. on when the first row looks like text headers above numbers). Enter sorts,
 * Esc cancels. Mount it while the host's `sort.dialog` is set.
 */
import { computed, nextTick, onMounted, ref } from "vue";
import { HelpTip } from "../help-tip";
import { useOfficeI18n } from "../i18n";
import { colLetters, type SortDialogPort } from "./sortFilter";

const props = defineProps<{ sort: SortDialogPort }>();
const emit = defineEmits<{
  /** The dialog closed: the host may focus its grid again. */
  (e: "done"): void;
}>();
const { t } = useOfficeI18n();
const box = ref<HTMLElement | null>(null);
const d = computed(() => props.sort.dialog.value!);
const keyCol = ref(d.value.keyCol);
const descending = ref(d.value.descending);
const header = ref(d.value.header);
const range = computed(() => `${colLetters(d.value.range.firstCol + 1)}${d.value.range.firstRow + 1}:${colLetters(d.value.range.lastCol + 1)}${d.value.range.lastRow + 1}`);
const columns = computed(() => {
  const r = d.value.range;
  const out: Array<{ col: number; label: string }> = [];
  for (let c = r.firstCol; c <= r.lastCol; c++) {
    const name = t("sort_col", { col: colLetters(c + 1) });
    const head = header.value ? d.value.headers[c - r.firstCol]?.trim() : "";
    out.push({ col: c, label: head ? `${name}: ${head}` : name });
  }
  return out;
});

onMounted(() => nextTick(() => box.value?.querySelector<HTMLSelectElement>("select")?.focus()));

async function submit() {
  emit("done");
  await props.sort.confirm({ keyCol: keyCol.value, descending: descending.value, header: header.value });
}
function cancel() {
  props.sort.cancel();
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

const LABEL = "ao:flex ao:items-center ao:gap-2";
const SELECT = "canvas-sort-select ao:flex-1 ao:min-w-0 ao:py-[2px] ao:px-[4px] ao:text-[13px] ao:text-foreground ao:bg-card ao:border ao:border-border ao:rounded-[4px]";
const BTN = "canvas-sort-btn ao:py-[2px] ao:px-[10px] ao:text-[12px] ao:border ao:rounded-[4px]";
</script>

<template>
  <div
    ref="box"
    class="canvas-sort-dialog ao:absolute ao:top-[40px] ao:left-1/2 ao:[transform:translateX(-50%)] ao:z-20 ao:flex ao:flex-col ao:gap-[6px] ao:min-w-[260px] ao:py-[10px] ao:px-[12px] ao:text-[13px] ao:bg-card ao:text-foreground ao:border ao:border-border ao:rounded-[6px] ao:[box-shadow:0_6px_20px_rgb(0_0_0/18%)]"
    role="dialog"
    :aria-label="t('sort_title', { range })"
    data-testid="canvas-sort-dialog"
    @keydown="onKey"
  >
    <div class="ao:flex ao:items-center ao:gap-1 ao:font-medium">
      {{ t("sort_title", { range }) }}
      <HelpTip :text="t('sort_tip')" testid="canvas-sort-help" side="bottom" />
    </div>
    <label :class="LABEL">
      <span class="ao:w-24">{{ t("sort_by") }}</span>
      <select v-model="keyCol" :class="SELECT" data-testid="canvas-sort-col">
        <option v-for="c in columns" :key="c.col" :value="c.col">{{ c.label }}</option>
      </select>
    </label>
    <label :class="LABEL">
      <span class="ao:w-24">{{ t("sort_order") }}</span>
      <select v-model="descending" :class="SELECT" data-testid="canvas-sort-order">
        <option :value="false">{{ t("sort_asc") }}</option>
        <option :value="true">{{ t("sort_desc") }}</option>
      </select>
    </label>
    <label :class="LABEL"><input v-model="header" type="checkbox" data-testid="canvas-sort-header" />{{ t("sort_has_header") }}</label>
    <div class="ao:flex ao:justify-end ao:gap-2 ao:pt-1">
      <button type="button" :class="[BTN, 'ao:border-border']" @click="cancel">{{ t("filter_cancel") }}</button>
      <button type="button" :class="[BTN, 'primary ao:bg-primary ao:text-white ao:border-primary']" data-testid="canvas-sort-ok" @click="submit">{{ t("sort_ok") }}</button>
    </div>
  </div>
</template>
