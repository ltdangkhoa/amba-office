<script setup lang="ts">
/**
 * The PivotTable Fields panel, docked beside the grid like Excel's pane. Top: the source
 * fields with checkboxes and a search box. Bottom: the areas Filters, Columns, Rows and Values;
 * chips drag between areas and reorder within one. Not drag-only: a focused chip moves with
 * the arrow keys, Delete removes it, and its ⋯ menu moves it to another area, sets a value's
 * aggregate and number format, or groups a date or number field. Layout, grand totals and
 * "Defer layout update" sit at the bottom. Mount it while the host's `fields.state` is set.
 */
import { computed, nextTick, ref } from "vue";
import { HelpTip } from "../help-tip";
import { useOfficeI18n, type OfficeMessageKey } from "../i18n";
import type { PivotAggName, PivotChipAt, PivotFieldKind, PivotFieldsPort, PivotFieldState, PivotZone } from "./pivot";

const props = defineProps<{ fields: PivotFieldsPort }>();
const emit = defineEmits<{
  /** The panel closed: the host may focus its grid again. */
  (e: "done"): void;
}>();
const { t } = useOfficeI18n();
const f = props.fields;
const m = f.model;
const root = ref<HTMLElement | null>(null);
const search = ref("");
const menu = ref<PivotChipAt | null>(null);
const interval = ref("10");
const DRAG = "application/x-amba-office-pivot-field";

const ZONE_KEY: Record<PivotZone, OfficeMessageKey> = { filters: "pivot_zone_filters", cols: "pivot_zone_cols", rows: "pivot_zone_rows", values: "pivot_zone_values" };
const AGG_KEY: Record<PivotAggName, OfficeMessageKey> = { sum: "pivot_agg_sum", count: "pivot_agg_count", average: "pivot_agg_average", min: "pivot_agg_min", max: "pivot_agg_max" };
const FORMATS = ["", "#,##0", "#,##0.00", "0%", "0.0"];
const GROUPS: Array<[string, OfficeMessageKey]> = [["years", "pivot_group_years"], ["quarters", "pivot_group_quarters"], ["months", "pivot_group_months"]];

const saved = computed(() => f.saved.value!);
const state = computed(() => f.state.value!);
const locked = computed(() => !!saved.value.notice);
const kinds = computed(() => new Map(saved.value.fields.map((x) => [x.name, x.kind] as const)));
const shown = computed(() => {
  const q = search.value.trim().toLowerCase();
  return saved.value.fields.filter((x) => !q || x.name.toLowerCase().includes(q));
});
const kindOf = (name: string): PivotFieldKind => kinds.value.get(name) ?? "text";
const aggKey = (agg: string): OfficeMessageKey | undefined => AGG_KEY[agg as PivotAggName];

function chips(z: PivotZone): Array<{ field: string; label: string; group: string | null }> {
  const s = state.value;
  if (z === "filters") return s.filters.map((x) => ({ field: x, label: x, group: null }));
  if (z === "values")
    return s.values.map((v) => {
      const k = aggKey(v.agg);
      return { field: v.field, label: `${k ? t(k) : v.agg} ${v.field}`, group: null };
    });
  return s[z].map((a) => ({ field: a.field, label: a.group ? `${a.field} (${groupLabel(a.group)})` : a.field, group: a.group }));
}

function groupLabel(g: string): string {
  const hit = GROUPS.find(([k]) => k === g);
  if (hit) return t(hit[1]);
  return g.startsWith("range:") ? t("pivot_group_step", { step: g.slice(6) }) : g;
}

async function focusChip(at: PivotChipAt) {
  await nextTick();
  root.value?.querySelector<HTMLElement>(`[data-chip="${at.zone}-${at.index}"]`)?.focus();
}

// Drag and drop: a field from the list, or a chip from an area.
function onDragStart(e: DragEvent, field: string, from: PivotChipAt | null) {
  e.dataTransfer?.setData(DRAG, JSON.stringify({ field, from }));
  if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
}
function onDragOver(e: DragEvent) {
  if (e.dataTransfer?.types.includes(DRAG)) e.preventDefault();
}
function read(e: DragEvent): { field: string; from: PivotChipAt | null } | null {
  try {
    return JSON.parse(e.dataTransfer?.getData(DRAG) || "null");
  } catch {
    return null;
  }
}
/** Drops on an area: before the chip under the pointer, else at the end. */
function onDrop(e: DragEvent, zone: PivotZone, index?: number) {
  e.preventDefault();
  e.stopPropagation();
  const d = read(e);
  if (!d) return;
  const to = { zone, index: index ?? state.value[zone].length };
  f.change((s) => (d.from ? m.moveChip(s, d.from, to, kindOf(d.field)) : m.addTo(s, d.field, to, kindOf(d.field))));
}
/** Dropping a chip back on the field list removes it. */
function onDropList(e: DragEvent) {
  e.preventDefault();
  const d = read(e);
  if (d?.from) f.change((s) => m.removeAt(s, d.from!));
}

function onChipKey(e: KeyboardEvent, at: PivotChipAt) {
  const step = e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : 0;
  if (step) {
    e.preventDefault();
    const to = at.index + step;
    if (to < 0 || to >= state.value[at.zone].length) return;
    f.change((s) => m.nudge(s, at, step as -1 | 1));
    void focusChip({ zone: at.zone, index: to });
  } else if (e.key === "Delete" || e.key === "Backspace") {
    e.preventDefault();
    f.change((s) => m.removeAt(s, at));
  } else if (e.key === "Enter" || e.key === " ") {
    e.preventDefault();
    menu.value = at;
  }
}

function moveTo(at: PivotChipAt, zone: PivotZone) {
  const field = m.chipField(state.value, at);
  menu.value = null;
  if (field === undefined) return;
  f.change((s) => m.moveChip(s, at, { zone, index: s[zone].length }, kindOf(field)));
  void focusChip({ zone, index: state.value[zone].length - 1 });
}
function run(fn: (s: PivotFieldState) => PivotFieldState) {
  menu.value = null;
  f.change(fn);
}
function onKey(e: KeyboardEvent) {
  e.stopPropagation();
  if (e.key === "Escape") {
    e.preventDefault();
    if (menu.value) menu.value = null;
    else close();
  }
}
function close() {
  void f.apply();
  f.close();
  emit("done");
}

const FIELD = "ao:py-[2px] ao:px-[4px] ao:text-[12px] ao:text-foreground ao:bg-card ao:border ao:border-border ao:rounded-[4px]";
const ICON_BTN = "icon-btn ao:py-0 ao:px-[4px] ao:leading-none";
const MENU_BTN = "ao:py-[2px] ao:px-[6px] ao:text-left ao:rounded-[3px] ao:hover:bg-muted";
const MENU_ON = "on ao:bg-muted";
const MENU_HEAD = "menu-head ao:mt-[4px] ao:font-medium ao:opacity-70";
const MENU_ROW = "menu-row ao:flex ao:items-center ao:gap-[4px]";
const CHECK_ROW = "ao:flex ao:items-center ao:gap-1";
</script>

<template>
  <aside
    ref="root"
    class="pivot-panel ao:relative ao:z-[15] ao:flex ao:flex-[0_0_260px] ao:flex-col ao:gap-[6px] ao:w-[260px] ao:min-h-0 ao:py-[8px] ao:px-[10px] ao:overflow-y-auto ao:text-[12px] ao:text-foreground ao:bg-card ao:border-l ao:border-l-border ao:[box-shadow:-4px_0_12px_rgb(0_0_0/8%)]"
    role="complementary"
    :aria-label="t('pivot_fields_title')"
    data-testid="canvas-pivot-fields"
    @keydown="onKey"
  >
    <header class="ao:flex ao:items-center ao:gap-1 ao:font-medium">
      <span class="ao:grow ao:truncate">{{ t("pivot_fields_title") }} · {{ saved.name }}</span>
      <HelpTip :text="t('pivot_fields_tip')" testid="canvas-pivot-fields-help" side="left" />
      <button type="button" :class="ICON_BTN" :aria-label="t('pivot_fields_close')" data-testid="canvas-pivot-fields-close" @click="close">×</button>
    </header>
    <p v-if="locked" class="notice ao:text-warning-strong" role="status">{{ saved.notice }}</p>

    <input v-model="search" type="search" :class="['field-search', FIELD]" :placeholder="t('pivot_fields_search')" :aria-label="t('pivot_fields_search')" data-testid="canvas-pivot-fields-search" />
    <ul
      class="field-list ao:max-h-[30%] ao:min-h-[60px] ao:overflow-y-auto ao:border ao:border-border ao:rounded-[4px] ao:py-[2px] ao:px-[4px]"
      data-testid="canvas-pivot-field-list"
      @dragover="onDragOver"
      @drop="onDropList"
    >
      <li v-for="x in shown" :key="x.name" :draggable="!locked" class="field ao:py-[1px] ao:px-0 ao:cursor-grab" :data-field="x.name" @dragstart="onDragStart($event, x.name, null)">
        <label :class="CHECK_ROW">
          <input type="checkbox" :checked="m.isUsed(state, x.name)" :disabled="locked" :data-testid="`canvas-pivot-field-${x.name}`" @change="f.change((s) => m.toggleField(s, x.name, x.kind, ($event.target as HTMLInputElement).checked))" />
          <span class="ao:truncate">{{ x.name }}</span>
        </label>
      </li>
    </ul>

    <div class="zones ao:grid ao:grid-cols-2 ao:gap-[6px]">
      <section
        v-for="z in m.ZONES"
        :key="z"
        class="zone ao:min-h-[64px] ao:p-[4px] ao:border ao:border-dashed ao:border-border ao:rounded-[4px]"
        :aria-label="t(ZONE_KEY[z])"
        :data-testid="`canvas-pivot-zone-${z}`"
        @dragover="onDragOver"
        @drop="onDrop($event, z)"
      >
        <div class="zone-title ao:mb-[2px] ao:font-medium ao:opacity-75">{{ t(ZONE_KEY[z]) }}</div>
        <div v-for="(c, i) in chips(z)" :key="`${z}-${i}-${c.field}`" class="chip-wrap ao:relative">
          <div
            class="chip ao:flex ao:items-center ao:gap-[2px] ao:my-[2px] ao:mx-0 ao:py-[1px] ao:px-[4px] ao:bg-muted ao:border ao:border-border ao:rounded-[4px] ao:[&[role=button]]:cursor-grab ao:focus-visible:[outline:2px_solid_var(--ao-color-primary)]"
            tabindex="0"
            role="button"
            :draggable="!locked"
            :data-chip="`${z}-${i}`"
            :data-testid="`canvas-pivot-chip-${z}-${i}`"
            :aria-label="t('pivot_chip_aria', { field: c.label, zone: t(ZONE_KEY[z]) })"
            @dragstart="onDragStart($event, c.field, { zone: z, index: i })"
            @dragover="onDragOver"
            @drop="onDrop($event, z, i)"
            @keydown="onChipKey($event, { zone: z, index: i })"
          >
            <span class="ao:grow ao:truncate">{{ c.label }}</span>
            <button type="button" :class="ICON_BTN" tabindex="-1" :aria-label="t('pivot_chip_menu')" :data-testid="`canvas-pivot-chip-menu-${z}-${i}`" @click.stop="menu = menu?.zone === z && menu.index === i ? null : { zone: z, index: i }">⋯</button>
          </div>
          <div
            v-if="menu && menu.zone === z && menu.index === i"
            class="chip-menu ao:absolute ao:top-full ao:left-0 ao:z-[2] ao:flex ao:flex-col ao:min-w-[150px] ao:p-[4px] ao:bg-card ao:border ao:border-border ao:rounded-[4px] ao:[box-shadow:0_4px_12px_rgb(0_0_0/15%)]"
            role="menu"
            :data-testid="`canvas-pivot-menu-${z}-${i}`"
          >
            <template v-if="z === 'values'">
              <button
                v-for="a in m.AGGS"
                :key="a"
                type="button"
                role="menuitemradio"
                :aria-checked="state.values[i].agg === a"
                :class="[MENU_BTN, state.values[i].agg === a && MENU_ON]"
                :data-testid="`canvas-pivot-agg-${a}`"
                @click="run((s) => m.setAgg(s, i, a))"
              >{{ t(AGG_KEY[a]) }}</button
              >
              <label :class="MENU_ROW">
                {{ t("pivot_number_format") }}
                <select :value="state.values[i].format ?? ''" :class="FIELD" data-testid="canvas-pivot-format" @change="run((s) => m.setFormat(s, i, ($event.target as HTMLSelectElement).value || null))">
                  <option v-for="code in FORMATS" :key="code" :value="code">{{ code || t("pivot_format_general") }}</option>
                </select>
              </label>
            </template>
            <template v-if="(z === 'rows' || z === 'cols') && kindOf(c.field) === 'date'">
              <div :class="MENU_HEAD">{{ t("pivot_group_menu") }}</div>
              <button
                v-for="[g, k] in GROUPS"
                :key="g"
                type="button"
                role="menuitemradio"
                :aria-checked="c.group === g"
                :class="[MENU_BTN, c.group === g && MENU_ON]"
                :data-testid="`canvas-pivot-group-${g}`"
                @click="run((s) => m.setGroup(s, { zone: z, index: i }, g))"
              >{{ t(k) }}</button
              >
              <button type="button" role="menuitemradio" :aria-checked="!c.group" :class="MENU_BTN" data-testid="canvas-pivot-group-none" @click="run((s) => m.setGroup(s, { zone: z, index: i }, null))">{{ t("pivot_group_none") }}</button>
            </template>
            <template v-if="(z === 'rows' || z === 'cols') && kindOf(c.field) === 'number'">
              <div :class="MENU_HEAD">{{ t("pivot_group_menu") }}</div>
              <label :class="MENU_ROW">
                {{ t("pivot_group_interval") }}
                <input v-model="interval" :class="['step', FIELD, 'ao:w-[48px]']" inputmode="numeric" data-testid="canvas-pivot-group-interval" />
                <button type="button" :class="MENU_BTN" @click="run((s) => m.setGroup(s, { zone: z, index: i }, /^[1-9][0-9]*$/.test(interval.trim()) ? `range:${interval.trim()}` : null))">OK</button>
              </label>
              <button type="button" :class="MENU_BTN" data-testid="canvas-pivot-group-none" @click="run((s) => m.setGroup(s, { zone: z, index: i }, null))">{{ t("pivot_group_none") }}</button>
            </template>
            <div :class="MENU_HEAD">{{ t("pivot_move_to") }}</div>
            <button v-for="to in m.ZONES.filter((y) => y !== z)" :key="to" type="button" role="menuitem" :class="MENU_BTN" :data-testid="`canvas-pivot-move-${to}`" @click="moveTo({ zone: z, index: i }, to)">{{ t(ZONE_KEY[to]) }}</button>
            <button type="button" role="menuitem" :class="MENU_BTN" data-testid="canvas-pivot-remove" @click="run((s) => m.removeAt(s, { zone: z, index: i }))">{{ t("pivot_remove") }}</button>
          </div>
        </div>
      </section>
    </div>

    <footer class="ao:flex ao:flex-col ao:gap-1">
      <label :class="MENU_ROW">
        {{ t("pivot_layout") }}
        <select :value="state.layout" :disabled="locked" :class="FIELD" data-testid="canvas-pivot-layout" @change="f.change((s) => ({ ...s, layout: ($event.target as HTMLSelectElement).value as typeof s.layout }))">
          <option value="compact">{{ t("pivot_layout_compact") }}</option>
          <option value="outline">{{ t("pivot_layout_outline") }}</option>
          <option value="tabular">{{ t("pivot_layout_tabular") }}</option>
        </select>
      </label>
      <label :class="CHECK_ROW"><input type="checkbox" :checked="state.totals" :disabled="locked" data-testid="canvas-pivot-totals" @change="f.change((s) => ({ ...s, totals: ($event.target as HTMLInputElement).checked }))" />{{ t("pivot_totals") }}</label>
      <div class="ao:flex ao:items-center ao:gap-1">
        <label :class="[CHECK_ROW, 'ao:grow']"><input type="checkbox" :checked="f.deferred.value" data-testid="canvas-pivot-defer" @change="f.setDeferred(($event.target as HTMLInputElement).checked)" />{{ t("pivot_defer") }}</label>
        <HelpTip :text="t('pivot_defer_tip')" testid="canvas-pivot-defer-help" side="left" />
        <button v-if="f.deferred.value" type="button" class="pivot-btn primary ao:py-[2px] ao:px-[10px] ao:border ao:rounded-[4px] ao:text-white ao:bg-primary ao:border-primary" data-testid="canvas-pivot-update" @click="void f.apply()">{{ t("pivot_update") }}</button>
      </div>
    </footer>
  </aside>
</template>
