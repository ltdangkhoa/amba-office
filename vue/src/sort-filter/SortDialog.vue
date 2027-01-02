<script setup lang="ts">
/**
 * "Sort…": the columns to sort by, each with its order (one column when the host's `maxKeys` is 1), and "My data has headers" (the host's plan sets its
 * starting value, e.g. on when the first row looks like text headers above numbers). Where the
 * host gives a column's colours, its order may be a colour of the fills or of the texts, put on top or at the bottom. Enter sorts,
 * Esc cancels. Mount it while the host's `sort.dialog` is set.
 */
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { HelpTip } from "../help-tip";
import { useOfficeI18n } from "../i18n";
import { Icon } from "../icon";
import ColorSwatch from "./ColorSwatch.vue";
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

/** The colours each column offers, by column and whether the first row stays out. */
const colors = ref<Record<string, { fills: string[]; inks: string[] } | null>>({});
const keyOf = (col: number) => `${col} ${header.value}`;
const offered = (col: number, cell: boolean) => colors.value[keyOf(col)]?.[cell ? "fills" : "inks"] ?? [];
const maxKeys = computed(() => (props.sort.colors ? (d.value.maxKeys ?? 1) : Math.min(d.value.maxKeys ?? 1, columns.value.length)));
/** Whether another level than `at` goes by the values of the column `col`. */
const taken = (col: number, at: number) => !levels.value[at]?.color && levels.value.some((l, i) => i !== at && !l.color && l.col === col);
const free = computed(() => columns.value.find((c) => !taken(c.col, -1)));

async function readColors() {
  if (!props.sort.colors) return;
  const first = header.value;
  for (const col of new Set(levels.value.map((l) => l.col))) {
    const key = `${col} ${first}`;
    if (key in colors.value) continue;
    colors.value[key] = null;
    colors.value[key] = await props.sort.colors(col, first);
  }
  // A colour the column does not have, now that it is another one, is no order.
  if (first !== header.value) return;
  for (const l of levels.value) {
    if (l.color && keyOf(l.col) in colors.value && !offered(l.col, l.color.cell).includes(l.color.color)) delete l.color;
  }
}
watch(() => [header.value, ...levels.value.map((l) => l.col)], readColors, { immediate: true });

const ways = [true, false];
const what = (cell: boolean) => t(cell ? "filter_color_fill" : "filter_color_text");
/** What a level's order is called in its list: the direction, in front of it what has the colour. */
const orderOf = (l: SortLevel) => (l.color ? `${l.color.cell ? "fill" : "text"} ${l.descending}` : String(l.descending));
function setOrder(l: SortLevel, e: Event) {
  const [by, way] = (e.target as HTMLSelectElement).value.split(" ");
  l.descending = (way ?? by) === "true";
  if (!way) {
    delete l.color;
    return;
  }
  const cell = by === "fill";
  if (l.color?.cell === cell) return;
  const used = levels.value.filter((o) => o !== l && o.col === l.col && o.color?.cell === cell).map((o) => o.color!.color);
  const all = offered(l.col, cell);
  l.color = { cell, color: all.find((c) => c !== "none" && !used.includes(c)) ?? all[0] };
}

async function add() {
  const next = free.value;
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
  await props.sort.confirm({ keyCol: first.col, descending: first.descending, ...(first.color ? { color: first.color } : {}), ...(then.length ? { then } : {}), header: header.value });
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
    <template v-for="(level, i) in levels" :key="i">
    <div :class="[LABEL, maxKeys > 1 && 'ao:w-[440px] ao:max-w-full']" role="group" :aria-label="t(i ? 'sort_then_by' : 'sort_by')" data-testid="canvas-sort-level">
      <span class="ao:w-24 ao:shrink-0">{{ t(i ? "sort_then_by" : "sort_by") }}</span>
      <select v-model="level.col" :class="SELECT" :aria-label="t(i ? 'sort_then_by' : 'sort_by')" :data-testid="i ? 'canvas-sort-then-col' : 'canvas-sort-col'">
        <option v-for="c in columns" :key="c.col" :value="c.col" :disabled="taken(c.col, i)">{{ c.label }}</option>
      </select>
      <select :value="orderOf(level)" :class="SELECT" :aria-label="t('sort_order')" :data-testid="i ? 'canvas-sort-then-order' : 'canvas-sort-order'" @change="setOrder(level, $event)">
        <option value="false">{{ t("sort_asc") }}</option>
        <option value="true">{{ t("sort_desc") }}</option>
        <template v-for="cell in ways" :key="String(cell)">
          <template v-if="offered(level.col, cell).length">
            <option :value="`${cell ? 'fill' : 'text'} false`">{{ t("sort_color_top", { what: what(cell) }) }}</option>
            <option :value="`${cell ? 'fill' : 'text'} true`">{{ t("sort_color_bottom", { what: what(cell) }) }}</option>
          </template>
        </template>
      </select>
      <button v-if="i" type="button" class="ao:flex ao:shrink-0 ao:p-[2px] ao:rounded-[4px] ao:hover:bg-muted" :aria-label="t('sort_remove_level')" :title="t('sort_remove_level')" data-testid="canvas-sort-remove" @click="remove(i)">
        <Icon icon="mdi:close" width="14" />
      </button>
      <span v-else-if="levels.length > 1" class="ao:w-[18px] ao:shrink-0" />
    </div>
    <div v-if="level.color" class="ao:flex ao:flex-wrap ao:gap-[4px] ao:pl-[104px]" role="group" :aria-label="what(level.color.cell)">
      <ColorSwatch
        v-for="c in offered(level.col, level.color.cell)"
        :key="c"
        :cell="level.color.cell"
        :color="c"
        :chosen="c === level.color.color"
        data-testid="canvas-sort-color"
        :data-level="i"
        @click="level.color = { cell: level.color.cell, color: c }"
      />
    </div>
    </template>
    <div v-if="maxKeys > 1">
      <button type="button" :class="[BTN, 'ao:border-border ao:disabled:opacity-50']" :disabled="levels.length >= maxKeys || !free" data-testid="canvas-sort-add" @click="add">{{ t("sort_add_level") }}</button>
    </div>
    <label :class="LABEL"><input v-model="header" type="checkbox" data-testid="canvas-sort-header" />{{ t("sort_has_header") }}</label>
    <div class="ao:flex ao:justify-end ao:gap-2 ao:pt-1">
      <button type="button" :class="[BTN, 'ao:border-border']" @click="cancel">{{ t("filter_cancel") }}</button>
      <button type="button" :class="[BTN, 'primary ao:bg-primary ao:text-white ao:border-primary']" data-testid="canvas-sort-ok" @click="submit">{{ t("sort_ok") }}</button>
    </div>
  </div>
</template>
