<script setup lang="ts">
/**
 * The replace row of a spreadsheet grid's find, inside `CellFindBar` under its find row: the
 * replacement, "Replace" / "Replace all", the options (match case, entire cell, look in formulas
 * or values, within the sheet or the workbook) and the count of what was replaced. Enter goes to
 * the next match, Shift+Enter to the previous one, Esc closes the row (`done`). The find box
 * above it holds the query.
 */
import { nextTick, onMounted } from "vue";
import { HelpTip } from "../help-tip";
import { Icon } from "../icon";
import { useOfficeI18n } from "../i18n";
import type { CellFindPort, CellReplacePort } from "./cellFind";

const props = defineProps<{ replace: CellReplacePort; find: CellFindPort }>();
const emit = defineEmits<{ (e: "done"): void }>();
const { t } = useOfficeI18n();
const r = props.replace;

onMounted(() => nextTick(() => props.find.input.value?.select()));

function onKey(e: KeyboardEvent) {
  r.onKey(e, () => emit("done"));
}

const FIELD = "ao:text-foreground ao:bg-card ao:border ao:border-border ao:rounded-[4px]";
const BTN = "canvas-replace-btn ao:text-[12px] ao:whitespace-nowrap ao:border ao:rounded-[4px] ao:disabled:opacity-50";
const SELECT = `canvas-replace-select ao:py-[1px] ao:px-[4px] ao:text-[12px] ${FIELD}`;
const LABEL = "ao:flex ao:items-center ao:gap-1";
</script>

<template>
  <div
    class="canvas-replace ao:flex ao:flex-col ao:gap-[6px] ao:pt-[6px] ao:border-t ao:border-t-border ao:text-[12px] ao:text-foreground"
    role="group"
    :aria-label="t('replace_title')"
    data-testid="canvas-replace"
  >
    <div class="ao:flex ao:items-center ao:gap-1">
      <input
        v-model="r.replacement.value"
        :ref="(el) => (r.input.value = el as HTMLInputElement | null)"
        type="text"
        :class="['canvas-replace-input ao:flex-1 ao:min-w-0 ao:py-[2px] ao:px-[6px] ao:text-[13px]', FIELD]"
        data-testid="canvas-replace-input"
        :placeholder="t('replace_placeholder')"
        :aria-label="t('replace_placeholder')"
        @keydown="onKey"
      />
      <button
        type="button"
        :class="[BTN, 'ao:py-[2px] ao:px-[10px] ao:border-border']"
        :disabled="!r.canEdit() || !find.query.value.trim()"
        data-testid="canvas-replace-one"
        @click="r.replaceOne()"
      >{{ t("replace_one") }}</button>
      <button
        type="button"
        :class="[BTN, 'primary ao:py-[2px] ao:px-[10px] ao:bg-primary ao:text-white ao:border-primary']"
        :disabled="!r.canEdit() || !find.query.value.trim()"
        data-testid="canvas-replace-all"
        @click="r.replaceAll()"
      >{{ t("replace_all") }}</button>
      <button
        type="button"
        :class="[BTN, 'icon ao:py-[2px] ao:px-[4px] ao:border-border']"
        :title="t('replace_close')"
        :aria-label="t('replace_close')"
        data-testid="canvas-replace-close"
        @click="r.close(); emit('done')"
      >
        <Icon icon="mdi:close" width="14" />
      </button>
    </div>
    <div class="ao:flex ao:flex-wrap ao:items-center ao:gap-x-3 ao:gap-y-1">
      <label :class="LABEL"><input v-model="r.matchCase.value" type="checkbox" data-testid="canvas-replace-case" />{{ t("replace_match_case") }}</label>
      <label :class="LABEL"><input v-model="r.entireCell.value" type="checkbox" data-testid="canvas-replace-entire" />{{ t("replace_entire") }}</label>
      <label :class="LABEL">{{ t("replace_look_in") }}
        <select v-model="r.lookIn.value" :class="SELECT" data-testid="canvas-replace-lookin">
          <option value="formulas">{{ t("replace_in_formulas") }}</option>
          <option value="values">{{ t("replace_in_values") }}</option>
        </select>
      </label>
      <label :class="LABEL">{{ t("replace_within") }}
        <select v-model="r.within.value" :class="SELECT" data-testid="canvas-replace-within">
          <option value="sheet">{{ t("replace_sheet") }}</option>
          <option value="workbook">{{ t("replace_workbook") }}</option>
        </select>
      </label>
      <HelpTip :text="t('replace_tip')" testid="canvas-replace-help" side="bottom" />
    </div>
    <div v-if="r.status.value" class="canvas-replace-status ao:text-[12px]" role="status" data-testid="canvas-replace-status">{{ r.status.value }}</div>
    <div v-else-if="find.query.value.trim()" class="canvas-replace-status muted ao:text-[12px] ao:opacity-70" data-testid="canvas-replace-total">{{ t("replace_total", { n: r.total.value }) }}</div>
  </div>
</template>
