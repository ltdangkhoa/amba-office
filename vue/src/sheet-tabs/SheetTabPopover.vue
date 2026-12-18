<script setup lang="ts">
/**
 * The sheet tab bar's small panels, opened above the bar: the list of every sheet (hidden ones
 * marked; a hidden one is unhidden from here), the delete confirm with the number of references
 * that become #REF!, the unhide list and the tab colour palette.
 */
import { Icon } from "../icon";
import { useOfficeI18n } from "../i18n";
import { SHEET_TAB_COLORS, type SheetPanel, type SheetTabItem } from "./sheetTabs";

const props = defineProps<{
  panel: SheetPanel;
  tabs: readonly SheetTabItem[];
  active: string | undefined;
  canEdit: boolean;
  /** Why a hidden sheet cannot be shown again (the format cannot save it): its tooltip. */
  unhideOff?: string;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "select", name: string): void;
  (e: "unhide", name: string): void;
  (e: "color", sheet: string, color: string | null): void;
  (e: "delete", sheet: string): void;
}>();

const { t } = useOfficeI18n();
const mark = (s: SheetTabItem) => (s.state === "veryHidden" ? t("sheet_very_hidden_mark") : s.state === "hidden" ? t("sheet_hidden_mark") : "");

const ROW =
  "sheet-panel-row ao:flex ao:items-center ao:gap-[6px] ao:w-full ao:min-h-[26px] ao:py-[3px] ao:px-[8px] ao:rounded-[5px] ao:bg-transparent ao:cursor-pointer ao:hover:not-disabled:bg-muted ao:disabled:cursor-not-allowed ao:disabled:opacity-60";
const rowClass = (active: boolean, hidden: boolean) => [
  ROW,
  active ? "active ao:text-primary ao:font-semibold" : hidden ? "sheet-hidden ao:text-muted-foreground ao:italic" : "ao:text-inherit",
];
const TITLE = "sheet-panel-title ao:pt-[6px] ao:px-[8px] ao:pb-[4px] ao:font-semibold";
const MARK = "sheet-panel-mark ao:text-[12px] ao:text-muted-foreground";
const NAME = "ao:truncate ao:grow ao:text-start";
const BTN =
  "sheet-panel-btn ao:py-[4px] ao:px-[12px] ao:rounded-[6px] ao:border ao:cursor-pointer ao:disabled:opacity-50 ao:disabled:cursor-not-allowed";
</script>

<template>
  <div
    class="sheet-panel ao:absolute ao:bottom-[calc(100%+4px)] ao:left-[8px] ao:z-30 ao:min-w-[200px] ao:max-w-[320px] ao:max-h-[320px] ao:overflow-y-auto ao:p-[4px] ao:bg-popover ao:border ao:border-border ao:rounded-[8px] ao:[box-shadow:var(--ao-shadow-dropdown)] ao:text-[12px] ao:text-foreground"
    role="dialog"
    data-testid="sheet-panel"
    :data-kind="panel.kind"
    @keydown.esc.stop="emit('close')"
  >
    <template v-if="panel.kind === 'list'">
      <button
        v-for="s in props.tabs"
        :key="s.name"
        type="button"
        :class="rowClass(s.name === props.active, s.state !== 'visible')"
        :disabled="s.state !== 'visible' && (!props.canEdit || !!props.unhideOff)"
        data-testid="sheet-list-item"
        :data-sheet="s.name"
        :title="s.state !== 'visible' && props.unhideOff ? props.unhideOff : s.name"
        @click="s.state === 'visible' ? emit('select', s.name) : emit('unhide', s.name)"
      >
        <span
          class="sheet-panel-swatch ao:w-[8px] ao:h-[8px] ao:rounded-[2px] ao:shrink-0"
          :style="s.tabColor ? { '--sheet-tab-color': `#${s.tabColor}` } : undefined"
          :class="s.tabColor ? 'ao:bg-(--sheet-tab-color)' : 'empty ao:bg-transparent ao:border ao:border-border'"
        ></span>
        <span :class="NAME">{{ s.name }}</span>
        <span v-if="mark(s)" :class="MARK">{{ mark(s) }}</span>
        <Icon v-if="s.name === props.active" icon="mdi:check" width="14" />
      </button>
    </template>

    <template v-else-if="panel.kind === 'unhide'">
      <div :class="TITLE">{{ t("sheet_unhide_title") }}</div>
      <button
        v-for="s in props.tabs.filter((x) => x.state === 'hidden')"
        :key="s.name"
        type="button"
        :class="rowClass(false, false)"
        data-testid="sheet-unhide-item"
        :data-sheet="s.name"
        :disabled="!props.canEdit || !!props.unhideOff"
        :title="props.unhideOff"
        @click="emit('unhide', s.name)"
      >
        <span :class="NAME">{{ s.name }}</span>
      </button>
    </template>

    <template v-else-if="panel.kind === 'color'">
      <div :class="TITLE">{{ t("sheet_color_title") }}</div>
      <div class="sheet-panel-palette ao:grid ao:grid-cols-[repeat(5,24px)] ao:gap-[6px] ao:pt-[4px] ao:px-[8px] ao:pb-[6px]">
        <button
          v-for="c in SHEET_TAB_COLORS"
          :key="c"
          type="button"
          class="sheet-panel-color ao:w-[24px] ao:h-[24px] ao:rounded-[5px] ao:border ao:border-border ao:bg-(--sheet-tab-color) ao:cursor-pointer ao:hover:outline-2 ao:hover:outline-primary"
          :style="{ '--sheet-tab-color': `#${c}` }"
          :aria-label="`#${c}`"
          :title="`#${c}`"
          data-testid="sheet-color"
          :data-color="c"
          @click="emit('color', panel.sheet, c)"
        ></button>
      </div>
      <button type="button" :class="rowClass(false, false)" data-testid="sheet-color-none" @click="emit('color', panel.sheet, null)">
        <Icon icon="mdi:cancel" width="14" /><span>{{ t("sheet_color_none") }}</span>
      </button>
    </template>

    <template v-else>
      <div :class="TITLE" data-testid="sheet-delete-title">{{ t("sheet_delete_title", { name: panel.sheet }) }}</div>
      <p class="sheet-panel-text ao:px-[8px] ao:pb-[6px] ao:m-0 ao:text-muted-foreground" data-testid="sheet-delete-refs">
        <template v-if="panel.refused">{{ t("sheet_delete_refused", { reason: panel.refused }) }}</template>
        <template v-else-if="panel.refs === null">{{ t("sheet_delete_checking") }}</template>
        <template v-else-if="panel.refs > 0">{{ t("sheet_delete_refs", { n: panel.refs }) }}</template>
        <template v-else>{{ t("sheet_delete_no_refs") }}</template>
      </p>
      <div class="sheet-panel-actions ao:flex ao:justify-end ao:gap-[6px] ao:p-[4px]">
        <button type="button" :class="[BTN, 'ao:border-border ao:bg-muted ao:text-foreground']" data-testid="sheet-delete-cancel" @click="emit('close')">{{ t("sheet_cancel") }}</button>
        <button
          type="button"
          :class="[BTN, 'danger ao:border-transparent ao:bg-destructive-solid ao:text-white']"
          data-testid="sheet-delete-ok"
          :disabled="!props.canEdit || panel.refs === null || !!panel.refused"
          @click="emit('delete', panel.sheet)"
        >
          {{ t("sheet_delete_ok") }}
        </button>
      </div>
    </template>
  </div>
</template>
