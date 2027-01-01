<script setup lang="ts">
/**
 * "Sort…": the columns to sort by, each with its order (one column when the host's `maxKeys` is 1), and "My data has headers" (the host's plan sets its
 * starting value, e.g. on when the first row looks like text headers above numbers). Enter sorts,
 * Esc cancels. Mount it while the host's `sort.dialog` is set.
 */
import { computed, nextTick, onMounted, ref } from "vue";
import { HelpTip } from "../help-tip";
import { useOfficeI18n } from "../i18n";
import { Icon } from "../icon";
import { colLetters, type SortDialogPort, type SortLevel } from "./sortFilter";

const props = defineProps<{ sort: SortDialogPort }>();
const emit = defineEmits<{
  /** The dialog closed: the host may focus its grid again. */
  (e: "done"): void;
}>();
const { t } = useOfficeI18n();
const box = ref<HTMLElement | null>(null);
const d = computed(() => props.sort.dialog.value!);
const levels = ref<SortLevel[]>([{ col: d.value.keyCol, descending: d.value.descending }]);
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

const maxKeys = computed(() => Math.min(d.value.maxKeys ?? 1, columns.value.length));
/** Whether another level than `at` goes by the column `col`. */
const taken = (col: number, at: number) => levels.value.some((l, i) => i !== at && l.col === col);

async function add() {
  const next = columns.value.find((c) => !taken(c.col, -1));
  if (!next || levels.value.length >= maxKeys.value) return;
  levels.value.push({ col: next.col, descending: false });
  await nextTick();
  const all = box.value?.querySelectorAll<HTMLSelectElement>('[data-testid="canvas-sort-then-col"]');
  all?.[all.length - 1]?.focus();
}
async function remove(at: number) {
  levels.value.splice(at, 1);
  await nextTick();
  box.value?.querySelector<HTMLElement>('[data-testid="canvas-sort-add"]')?.focus();
}

onMounted(() => nextTick(() => box.value?.querySelector<HTMLSelectElement>("select")?.focus()));

async function submit() {
  emit("done");
  const [first, ...then] = levels.value.map((l) => ({ ...l }));
  await props.sort.confirm({ keyCol: first.col, descending: first.descending, ...(then.length ? { then } : {}), header: header.value });
}
function cancel() {
  props.sort.cancel();
  emit("done");
}
function onKey(e: KeyboardEvent) {
  e.stopPropagation();
  // Enter on a button presses that button.
  if (e.key === "Enter" && !(e.target instanceof HTMLButtonElement)) {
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
    class="canvas-sort-dialog ao:absolute ao:top-[40px] ao:left-1/2 ao:[transform:translateX(-50%)] ao:z-20 ao:flex ao:flex-col ao:gap-[6px] ao:min-w-[260px] ao:max-w-[96%] ao:max-h-[80%] ao:overflow-y-auto ao:py-[10px] ao:px-[12px] ao:text-[13px] ao:bg-card ao:text-foreground ao:border ao:border-border ao:rounded-[6px] ao:[box-shadow:0_6px_20px_rgb(0_0_0/18%)]"
    role="dialog"
    :aria-label="t('sort_title', { range })"
    data-testid="canvas-sort-dialog"
    @keydown="onKey"
  >
    <div class="ao:flex ao:items-center ao:gap-1 ao:font-medium">
      {{ t("sort_title", { range }) }}
      <HelpTip :text="t('sort_tip')" testid="canvas-sort-help" side="bottom" />
    </div>
    <div v-for="(level, i) in levels" :key="i" :class="[LABEL, maxKeys > 1 && 'ao:w-[440px] ao:max-w-full']" role="group" :aria-label="t(i ? 'sort_then_by' : 'sort_by')" data-testid="canvas-sort-level">
      <span class="ao:w-24 ao:shrink-0">{{ t(i ? "sort_then_by" : "sort_by") }}</span>
      <select v-model="level.col" :class="SELECT" :aria-label="t(i ? 'sort_then_by' : 'sort_by')" :data-testid="i ? 'canvas-sort-then-col' : 'canvas-sort-col'">
        <option v-for="c in columns" :key="c.col" :value="c.col" :disabled="taken(c.col, i)">{{ c.label }}</option>
      </select>
      <select v-model="level.descending" :class="SELECT" :aria-label="t('sort_order')" :data-testid="i ? 'canvas-sort-then-order' : 'canvas-sort-order'">
        <option :value="false">{{ t("sort_asc") }}</option>
        <option :value="true">{{ t("sort_desc") }}</option>
      </select>
      <button v-if="i" type="button" class="ao:flex ao:shrink-0 ao:p-[2px] ao:rounded-[4px] ao:hover:bg-muted" :aria-label="t('sort_remove_level')" :title="t('sort_remove_level')" data-testid="canvas-sort-remove" @click="remove(i)">
        <Icon icon="mdi:close" width="14" />
      </button>
      <span v-else-if="levels.length > 1" class="ao:w-[18px] ao:shrink-0" />
    </div>
    <div v-if="maxKeys > 1">
      <button type="button" :class="[BTN, 'ao:border-border ao:disabled:opacity-50']" :disabled="levels.length >= maxKeys" data-testid="canvas-sort-add" @click="add">{{ t("sort_add_level") }}</button>
    </div>
    <label :class="LABEL"><input v-model="header" type="checkbox" data-testid="canvas-sort-header" />{{ t("sort_has_header") }}</label>
    <div class="ao:flex ao:justify-end ao:gap-2 ao:pt-1">
      <button type="button" :class="[BTN, 'ao:border-border']" @click="cancel">{{ t("filter_cancel") }}</button>
      <button type="button" :class="[BTN, 'primary ao:bg-primary ao:text-white ao:border-primary']" data-testid="canvas-sort-ok" @click="submit">{{ t("sort_ok") }}</button>
    </div>
  </div>
</template>
