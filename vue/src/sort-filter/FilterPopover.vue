<script setup lang="ts">
/**
 * The popover of a filter column: sort A→Z / Z→A, a search box, the checklist of the column's
 * shown values with "(Select all)" and "(Blanks)", OK and Cancel. With a rule model, a
 * column also offers "Number filters…", "Date filters…" or "Text filters…", which swaps the checklist for the
 * rule form (`FilterRuleForm`).
 * Dates are listed by year, month and day, the latest year first; a year opens with its chevron or →.
 * Keyboard: ↑ ↓ move, → ← open and close a year or month, Space ticks, Enter is OK, Esc is Cancel. With a search typed, OK keeps
 * only the ticked values that match it, as Excel does. Every value ticked clears the column.
 */
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { Icon } from "../icon";
import { useOfficeI18n } from "../i18n";
import FilterRuleForm from "./FilterRuleForm.vue";
import ColorSwatch from "./ColorSwatch.vue";
import IconSwatch from "./IconSwatch.vue";
import type { AutoFilterPort, FilterIcon, FilterColumn, FilterRule, FilterRuleModel, FilterValues } from "./sortFilter";

const props = defineProps<{
  title: string;
  /** Null while loading. */
  values: FilterValues | null;
  checked: string[];
  checkedDays?: string[];
  blankChecked: boolean;
  /** The column has a criterion that is not a value list (shown as a note). */
  other?: boolean;
  /** The note shown for `other`; the package's own sentence by default. */
  otherNote?: string;
  /** Offers the colours of `values`. */
  colors?: boolean;
  /** Draws an icon of `values`; without it none are offered. */
  drawIcon?: AutoFilterPort["drawIcon"];
  /** The column filters now (Clear is offered). */
  filtered?: boolean;
  /** The column's current filter, if any (the rule form starts from its rule). */
  column?: FilterColumn | null;
  /** The rule form's model; without it no rule form is offered. */
  rules?: FilterRuleModel;
}>();
const emit = defineEmits<{
  (e: "ok", values: string[], blank: boolean, all: boolean, days: string[]): void;
  (e: "cancel"): void;
  (e: "color", cell: boolean, color: string): void;
  (e: "icon", icon: FilterIcon): void;
  (e: "sort", descending: boolean): void;
  (e: "clear"): void;
  (e: "rule", rule: FilterRule): void;
}>();

const { t } = useOfficeI18n();
const query = ref("");
const ticked = ref(new Set(props.checked));
const tickedDays = ref(new Set(props.checkedDays));
const opened = ref(new Set<string>());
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
/** The colours to filter by: of the fills, then of the texts. */
const colorRows = computed(() => {
  if (!props.colors) return [];
  const row = (cell: boolean, colors: string[] = []) => ({ cell, label: t(cell ? "filter_color_fill" : "filter_color_text"), colors });
  return [row(true, props.values?.fills), row(false, props.values?.inks)].filter((r) => r.colors.length);
});
/** The icons to filter by. */
const icons = computed(() => (props.drawIcon && props.values?.icons) || []);
const isOwnIcon = (icon: FilterIcon) => props.column?.icon?.set === icon.set && props.column.icon.index === icon.index;
const isOwnColor = (cell: boolean, color: string) => props.column?.color?.cell === cell && props.column.color.color === color;

const hasRule = computed(() => !!(props.column?.color || props.column?.icon || props.column?.custom || props.column?.top10 || props.column?.dynamic));

watch(
  () => [props.values, props.checked, props.checkedDays, props.blankChecked] as const,
  () => {
    ticked.value = new Set(props.checked);
    tickedDays.value = new Set(props.checkedDays);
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

/** The days on the list: with a search those whose text, year or month matches. */
const visibleDays = computed(() => {
  const days = props.values?.days ?? [];
  const q = fold(query.value.trim());
  return q ? days.filter((d) => [d.text, d.day, d.day.slice(0, 4), monthLabel(d.day)].some((x) => fold(x).includes(q))) : days;
});
const monthLabel = (day: string) => t("filter_dyn_month", { n: Number(day.slice(5, 7)) });

/** `key` is `2026`, `2026-10` or `2026-10-03`: a group holds the days that start with it. */
type DateRow = { kind: "date"; key: string; label: string; level: number; open?: boolean };
type Row = { kind: "all" } | { kind: "item"; value: string } | { kind: "blank" } | DateRow;
const dateRows = computed<DateRow[]>(() => {
  const groups = new Map<string, Map<string, string[]>>();
  for (const { day } of visibleDays.value) {
    const [y, m] = [day.slice(0, 4), day.slice(0, 7)];
    const months = groups.get(y) ?? new Map<string, string[]>();
    groups.set(y, months.set(m, [...(months.get(m) ?? []), day]));
  }
  const isOpen = (key: string) => !!query.value.trim() || opened.value.has(key);
  const out: DateRow[] = [];
  for (const [y, months] of [...groups].reverse()) {
    out.push({ kind: "date", key: y, label: String(Number(y)), level: 1, open: isOpen(y) });
    if (!isOpen(y)) continue;
    for (const [m, days] of months) {
      out.push({ kind: "date", key: m, label: monthLabel(m), level: 2, open: isOpen(m) });
      if (isOpen(m)) out.push(...days.map((key) => ({ kind: "date" as const, key, label: String(Number(key.slice(8))), level: 3 })));
    }
  }
  return out;
});
const rows = computed<Row[]>(() => [
  { kind: "all" },
  ...dateRows.value,
  ...visible.value.map((value) => ({ kind: "item" as const, value })),
  ...(showBlank.value ? [{ kind: "blank" as const }] : []),
]);

/** How many of the listed days of a year, month or day are ticked, in one pass over them. */
const dayCounts = computed(() => {
  const out = new Map<string, { on: number; of: number }>();
  for (const { day } of visibleDays.value)
    for (const key of [day.slice(0, 4), day.slice(0, 7), day]) {
      const c = out.get(key) ?? { on: 0, of: 0 };
      c.of++;
      if (tickedDays.value.has(day)) c.on++;
      out.set(key, c);
    }
  return out;
});

const allChecked = computed(() => visible.value.every((v) => ticked.value.has(v)) && visibleDays.value.every((d) => tickedDays.value.has(d.day)) && (!showBlank.value || blank.value));
const someChecked = computed(() => visible.value.some((v) => ticked.value.has(v)) || visibleDays.value.some((d) => tickedDays.value.has(d.day)) || (showBlank.value && blank.value));

function isChecked(r: Row): boolean {
  if (r.kind === "all") return allChecked.value;
  if (r.kind === "blank") return blank.value;
  if (r.kind === "item") return ticked.value.has(r.value);
  const c = dayCounts.value.get(r.key);
  return !!c && c.on === c.of;
}

/** Some of it is ticked, not all. */
function isPartly(r: Row): boolean {
  if (r.kind === "all") return !allChecked.value && someChecked.value;
  return r.kind === "date" && !isChecked(r) && !!dayCounts.value.get(r.key)?.on;
}

function setAll<T>(of: Set<T>, keys: readonly T[], on: boolean): Set<T> {
  const next = new Set(of);
  for (const k of keys) {
    if (on) next.add(k);
    else next.delete(k);
  }
  return next;
}

function toggle(r: Row) {
  const on = !isChecked(r);
  if (r.kind === "all" || r.kind === "date") {
    const key = r.kind === "date" ? r.key : "";
    tickedDays.value = setAll(tickedDays.value, visibleDays.value.filter((d) => d.day.startsWith(key)).map((d) => d.day), on);
  }
  if (r.kind === "all") {
    ticked.value = setAll(ticked.value, visible.value, on);
    if (showBlank.value) blank.value = on;
  } else if (r.kind === "blank") blank.value = on;
  else if (r.kind === "item") ticked.value = setAll(ticked.value, [r.value], on);
}

function setOpen(r: DateRow, open: boolean) {
  if (r.open !== undefined) opened.value = setAll(opened.value, [r.key], open);
}

/** What OK writes: the ticked values (matching the search when one is typed). */
const picked = computed(() => {
  const searching = !!query.value.trim();
  const values = visible.value.filter((v) => ticked.value.has(v));
  const days = visibleDays.value.map((d) => d.day).filter((d) => tickedDays.value.has(d));
  const withBlank = !searching && !!props.values?.blank && blank.value;
  return { values, days, blank: withBlank, all: !searching && !!props.values && allChecked.value };
});
const canOk = computed(() => !!props.values && (picked.value.values.length > 0 || picked.value.days.length > 0 || picked.value.blank));

function ok() {
  if (!canOk.value) return;
  const p = picked.value;
  emit("ok", p.values, p.blank, p.all, p.days);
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
    case "ArrowRight":
    case "ArrowLeft": {
      const r = rows.value[index.value];
      if (inSearch || r?.kind !== "date") return;
      e.preventDefault();
      setOpen(r, e.key === "ArrowRight");
      break;
    }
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
      <div v-for="row in colorRows" :key="row.label" class="fp-colors ao:flex ao:items-start ao:gap-[6px] ao:py-[3px] ao:px-[4px]" role="group" :aria-label="row.label">
        <Icon :icon="row.cell ? 'mdi:format-color-fill' : 'mdi:format-color-text'" width="16" :title="row.label" />
        <div class="ao:flex ao:flex-wrap ao:gap-[4px]">
          <ColorSwatch
            v-for="c in row.colors"
            :key="c"
            :cell="row.cell"
            :color="c"
            :chosen="isOwnColor(row.cell, c)"
            data-testid="canvas-filter-color"
            @click="emit('color', row.cell, c)"
          />
        </div>
      </div>
      <div v-if="icons.length && drawIcon" class="ao:flex ao:items-start ao:gap-[6px] ao:py-[3px] ao:px-[4px]" role="group" :aria-label="t('filter_icon')">
        <Icon icon="mdi:shape-outline" width="16" :title="t('filter_icon')" />
        <div class="ao:flex ao:flex-wrap ao:gap-[4px]">
          <IconSwatch v-for="icon in icons" :key="`${icon.set} ${icon.index}`" :icon="icon" :chosen="isOwnIcon(icon)" :draw="drawIcon" data-testid="canvas-filter-icon" @click="emit('icon', icon)" />
        </div>
      </div>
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
          :key="r.kind === 'item' ? `v:${r.value}` : r.kind === 'date' ? `d:${r.key}` : r.kind"
          :class="[ROW, { 'active ao:bg-primary-soft': i === index, all: r.kind === 'all' }]"
          role="option"
          :aria-selected="isChecked(r)"
          :data-i="i"
          :data-kind="r.kind"
          :data-date="r.kind === 'date' ? r.key : undefined"
          :aria-expanded="r.kind === 'date' ? r.open : undefined"
          :aria-level="r.kind === 'date' ? r.level : undefined"
          data-testid="canvas-filter-item"
          @click="
            index = i;
            toggle(r);
          "
        >
          <template v-if="r.kind === 'date'">
            <span class="ao:flex-none" :style="{ width: `${(r.level - 1) * 16}px` }" />
            <button
              v-if="r.open !== undefined"
              type="button"
              tabindex="-1"
              class="fp-open ao:flex ao:flex-none ao:p-0"
              data-testid="canvas-filter-open-date"
              :title="t(r.open ? 'filter_date_close' : 'filter_date_open')"
              :aria-label="t(r.open ? 'filter_date_close' : 'filter_date_open')"
              @click.stop="
                index = i;
                setOpen(r, !r.open);
              "
            >
              <Icon :icon="r.open ? 'mdi:chevron-down' : 'mdi:chevron-right'" width="16" />
            </button>
            <span v-else class="ao:w-4 ao:flex-none" />
          </template>
          <input type="checkbox" tabindex="-1" :checked="isChecked(r)" :indeterminate="isPartly(r)" @click.prevent />
          <span class="fp-text ao:overflow-hidden ao:text-ellipsis">{{ r.kind === "all" ? t("filter_select_all") : r.kind === "blank" ? t("filter_blank") : r.kind === "date" ? r.label : r.value }}</span>
        </div>
        <div v-if="!visible.length && !visibleDays.length && query" :class="NOTE">{{ t("filter_none") }}</div>
      </div>
      <div v-if="values?.truncated" :class="NOTE" data-testid="canvas-filter-truncated">{{ t("filter_truncated", { n: values.items.length + (values.days?.length ?? 0) }) }}</div>
      <div class="fp-buttons ao:flex ao:justify-end ao:gap-[6px] ao:pt-[6px]">
        <button type="button" :class="[BTN, BTN_REST]" data-testid="canvas-filter-cancel" @click="emit('cancel')">{{ t("filter_cancel") }}</button>
        <button type="button" :class="[BTN, BTN_PRIMARY]" data-testid="canvas-filter-ok" :disabled="!canOk" @click="ok">{{ t("filter_ok") }}</button>
      </div>
    </template>
  </div>
</template>
