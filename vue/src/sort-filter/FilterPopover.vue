<script setup lang="ts">
/**
 * The popover of a filter column: sort A→Z / Z→A, a search box, the checklist of the column's
 * shown values with "(Select all)" and "(Blanks)", OK and Cancel. With a rule model, a
 * column also offers "Number filters…", "Date filters…" or "Text filters…", which swaps the checklist for the
 * rule form (`FilterRuleForm`).
 * Keyboard: ↑ ↓ move, Space ticks, Enter is OK, Esc is Cancel. With a search typed, OK keeps
 * only the ticked values that match it, as Excel does. Every value ticked clears the column.
 */
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { Icon } from "../icon";
import { useOfficeI18n } from "../i18n";
import FilterRuleForm from "./FilterRuleForm.vue";
import type { FilterColumn, FilterRule, FilterRuleModel, FilterValues } from "./sortFilter";

const props = defineProps<{
  title: string;
  /** Null while loading. */
  values: FilterValues | null;
  checked: string[];
  blankChecked: boolean;
  /** The column has a criterion that is not a value list (shown as a note). */
  other?: boolean;
  /** The note shown for `other`; the package's own sentence by default. */
  otherNote?: string;
  /** The column filters now (Clear is offered). */
  filtered?: boolean;
  /** The column's current filter, if any (the rule form starts from its rule). */
  column?: FilterColumn | null;
  /** The rule form's model; without it no rule form is offered. */
  rules?: FilterRuleModel;
}>();
const emit = defineEmits<{
  (e: "ok", values: string[], blank: boolean, all: boolean): void;
  (e: "cancel"): void;
  (e: "sort", descending: boolean): void;
  (e: "clear"): void;
  (e: "rule", rule: FilterRule): void;
}>();

const { t } = useOfficeI18n();
const query = ref("");
const ticked = ref(new Set(props.checked));
const blank = ref(props.blankChecked);
const index = ref(0);
const search = ref<HTMLInputElement | null>(null);
const list = ref<HTMLElement | null>(null);
const ruleOpen = ref(false);
/** What the column holds, when it offers a rule form. */
const ruleKind = computed(() => {
  const kind = props.values?.kind;
  return props.rules && kind && (kind !== "text" || props.rules.textOps?.length) ? kind : null;
});
const RULE_LABEL = { number: "filter_number", date: "filter_date", text: "filter_text" } as const;
const hasRule = computed(() => !!(props.column?.custom || props.column?.top10 || props.column?.dynamic));

watch(
  () => [props.values, props.checked, props.blankChecked] as const,
  () => {
    ticked.value = new Set(props.checked);
    blank.value = props.blankChecked;
  },
);

const fold = (s: string) => s.normalize("NFD").replace(/[̀-ͯ]/g, "").replace(/đ/g, "d").replace(/Đ/g, "D").toLowerCase();
const visible = computed(() => {
  const items = props.values?.items ?? [];
  const q = fold(query.value.trim());
  return q ? items.filter((v) => fold(v).includes(q)) : items;
});
const showBlank = computed(() => !!props.values?.blank && !query.value.trim());

type Row = { kind: "all" } | { kind: "item"; value: string } | { kind: "blank" };
const rows = computed<Row[]>(() => [{ kind: "all" }, ...visible.value.map((value) => ({ kind: "item" as const, value })), ...(showBlank.value ? [{ kind: "blank" as const }] : [])]);

const allChecked = computed(() => visible.value.every((v) => ticked.value.has(v)) && (!showBlank.value || blank.value));
const someChecked = computed(() => visible.value.some((v) => ticked.value.has(v)) || (showBlank.value && blank.value));

function isChecked(r: Row): boolean {
  if (r.kind === "all") return allChecked.value;
  if (r.kind === "blank") return blank.value;
  return ticked.value.has(r.value);
}

function toggle(r: Row) {
  const next = new Set(ticked.value);
  if (r.kind === "all") {
    const on = !allChecked.value;
    for (const v of visible.value) {
      if (on) next.add(v);
      else next.delete(v);
    }
    if (showBlank.value) blank.value = on;
  } else if (r.kind === "blank") {
    blank.value = !blank.value;
  } else if (next.has(r.value)) next.delete(r.value);
  else next.add(r.value);
  ticked.value = next;
}

/** What OK writes: the ticked values (matching the search when one is typed). */
const picked = computed(() => {
  const searching = !!query.value.trim();
  const values = visible.value.filter((v) => ticked.value.has(v));
  const withBlank = !searching && !!props.values?.blank && blank.value;
  const items = props.values?.items ?? [];
  const all = !searching && values.length === items.length && (!props.values?.blank || blank.value);
  return { values, blank: withBlank, all };
});
const canOk = computed(() => !!props.values && (picked.value.values.length > 0 || picked.value.blank));

function ok() {
  if (!canOk.value) return;
  const p = picked.value;
  emit("ok", p.values, p.blank, p.all);
}

function move(delta: number) {
  index.value = Math.max(0, Math.min(rows.value.length - 1, index.value + delta));
  if (document.activeElement === search.value) list.value?.focus({ preventScroll: true });
  void nextTick(() => list.value?.querySelector<HTMLElement>(`[data-i="${index.value}"]`)?.scrollIntoView?.({ block: "nearest" }));
}

function onKey(e: KeyboardEvent) {
  // The grid never sees the popover's keys; the rule form handles its own.
  e.stopPropagation();
  if (ruleOpen.value) return;
  const inSearch = e.target === search.value;
  switch (e.key) {
    case "ArrowDown":
      e.preventDefault();
      move(inSearch ? 0 : 1);
      break;
    case "ArrowUp":
      e.preventDefault();
      if (!inSearch && index.value === 0) search.value?.focus();
      else move(-1);
      break;
    case " ":
      if (inSearch) return;
      e.preventDefault();
      if (rows.value[index.value]) toggle(rows.value[index.value]);
      break;
    case "Enter":
      e.preventDefault();
      ok();
      break;
    case "Escape":
      e.preventDefault();
      emit("cancel");
      break;
  }
}

watch(query, () => (index.value = 0));
onMounted(() => nextTick(() => search.value?.focus({ preventScroll: true })));

const ACTION = "fp-action ao:flex ao:items-center ao:gap-[6px] ao:py-[3px] ao:px-[4px] ao:text-left ao:rounded-[4px] ao:hover:bg-muted";
const NOTE = "fp-note ao:p-[4px] ao:text-[12px] ao:text-muted-foreground";
const ROW = "fp-row ao:flex ao:items-center ao:gap-[6px] ao:h-[24px] ao:py-0 ao:px-[6px] ao:cursor-pointer ao:whitespace-nowrap";
const BTN = "fp-btn ao:py-[2px] ao:px-[12px] ao:text-[12px] ao:border ao:rounded-[4px] ao:disabled:opacity-50";
const BTN_REST = "ao:border-border";
const BTN_PRIMARY = "primary ao:bg-primary ao:text-white ao:border-primary";
</script>

<template>
  <div
    class="fp ao:absolute ao:z-6 ao:box-border ao:flex ao:flex-col ao:gap-[2px] ao:w-[248px] ao:p-[6px] ao:pointer-events-auto ao:text-[13px] ao:text-foreground ao:bg-card ao:border ao:border-border ao:rounded-[6px] ao:[box-shadow:0_6px_20px_rgb(0_0_0/22%)]"
    role="dialog"
    :aria-label="title"
    data-testid="canvas-filter-popover"
    @keydown="onKey"
    @pointerdown.stop
    @mousedown.stop
    @dblclick.stop
    @contextmenu.stop
    @wheel.stop
  >
    <div class="fp-title ao:pt-[2px] ao:px-[4px] ao:pb-[4px] ao:font-semibold ao:whitespace-nowrap ao:overflow-hidden ao:text-ellipsis" :title="title">{{ title }}</div>
    <button type="button" :class="ACTION" data-testid="canvas-filter-sort-asc" @click="emit('sort', false)">
      <Icon icon="mdi:sort-alphabetical-ascending" width="16" /><span>{{ t("sort_asc") }}</span>
    </button>
    <button type="button" :class="ACTION" data-testid="canvas-filter-sort-desc" @click="emit('sort', true)">
      <Icon icon="mdi:sort-alphabetical-descending" width="16" /><span>{{ t("sort_desc") }}</span>
    </button>
    <button v-if="filtered" type="button" :class="ACTION" data-testid="canvas-filter-clear" @click="emit('clear')">
      <Icon icon="mdi:filter-remove-outline" width="16" /><span>{{ t("filter_clear") }}</span>
    </button>
    <button v-if="ruleKind && !ruleOpen" type="button" :class="ACTION" data-testid="canvas-filter-rule-open" :data-kind="ruleKind" @click="ruleOpen = true">
      <Icon icon="mdi:filter-cog-outline" width="16" /><span>{{ t(RULE_LABEL[ruleKind]) }}</span>
    </button>
    <FilterRuleForm
      v-if="ruleOpen && ruleKind && rules"
      :kind="ruleKind"
      :model="rules"
      :column="column"
      @apply="(r: FilterRule) => emit('rule', r)"
      @back="ruleOpen = false"
      @cancel="emit('cancel')"
    />
    <template v-else>
      <div v-if="other" :class="NOTE" data-testid="canvas-filter-other">{{ otherNote ?? t("filter_other") }}</div>
      <div v-else-if="hasRule" :class="NOTE" data-testid="canvas-filter-rule-active">{{ t("filter_rule_active") }}</div>
      <input
        ref="search"
        v-model="query"
        type="search"
        class="fp-search ao:my-[4px] ao:mx-0 ao:py-[3px] ao:px-[6px] ao:text-[13px] ao:text-foreground ao:bg-card ao:border ao:border-border ao:rounded-[4px]"
        data-testid="canvas-filter-search"
        :placeholder="t('filter_search')"
        :aria-label="t('filter_search')"
      />
      <div v-if="!values" :class="NOTE">{{ t("filter_loading") }}</div>
      <div
        v-else
        ref="list"
        class="fp-list ao:max-h-[220px] ao:overflow-y-auto ao:border ao:border-border ao:rounded-[4px] ao:outline-none"
        role="listbox"
        aria-multiselectable="true"
        tabindex="-1"
        data-testid="canvas-filter-list"
      >
        <div
          v-for="(r, i) in rows"
          :key="r.kind === 'item' ? `v:${r.value}` : r.kind"
          :class="[ROW, { 'active ao:bg-primary-soft': i === index, all: r.kind === 'all' }]"
          role="option"
          :aria-selected="isChecked(r)"
          :data-i="i"
          :data-kind="r.kind"
          data-testid="canvas-filter-item"
          @click="
            index = i;
            toggle(r);
          "
        >
          <input type="checkbox" tabindex="-1" :checked="isChecked(r)" :indeterminate="r.kind === 'all' && !allChecked && someChecked" @click.prevent />
          <span class="fp-text ao:overflow-hidden ao:text-ellipsis">{{ r.kind === "all" ? t("filter_select_all") : r.kind === "blank" ? t("filter_blank") : r.value }}</span>
        </div>
        <div v-if="!visible.length && query" :class="NOTE">{{ t("filter_none") }}</div>
      </div>
      <div v-if="values?.truncated" :class="NOTE" data-testid="canvas-filter-truncated">{{ t("filter_truncated", { n: values.items.length }) }}</div>
      <div class="fp-buttons ao:flex ao:justify-end ao:gap-[6px] ao:pt-[6px]">
        <button type="button" :class="[BTN, BTN_REST]" data-testid="canvas-filter-cancel" @click="emit('cancel')">{{ t("filter_cancel") }}</button>
        <button type="button" :class="[BTN, BTN_PRIMARY]" data-testid="canvas-filter-ok" :disabled="!canOk" @click="ok">{{ t("filter_ok") }}</button>
      </div>
    </template>
  </div>
</template>
