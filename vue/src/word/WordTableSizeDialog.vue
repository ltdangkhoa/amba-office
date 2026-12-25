<script setup lang="ts">
/**
 * "Column width" and "Row height" of the Word table menu: one number in centimetres
 * (and, for a row, whether it is a minimum or exact height). "Apply" writes it as one user
 * edit (one undo step); the column border can also be dragged on the page.
 */
import { computed, reactive, ref, watch } from "vue";
import { HelpTip } from "../help-tip";
import { useWordPort } from "./port";
import type { WordTextKey } from "./wordMessages";
import type { DocxHeightRule } from "./types";
import type { useWordTable } from "./useWordTable";
import { columnWidthFromCm, rowHeightEdit, twipsToCm } from "./wordTableSize";

const props = defineProps<{ table: ReturnType<typeof useWordTable> }>();
const {
  t,
  dialog: { Dialog, DialogContent, DialogDescription, DialogTitle },
} = useWordPort<WordTextKey>();

const RULES: Array<[DocxHeightRule, "wtbl_height_at_least" | "wtbl_height_exact" | "wtbl_height_auto"]> = [
  ["atLeast", "wtbl_height_at_least"],
  ["exact", "wtbl_height_exact"],
  ["auto", "wtbl_height_auto"],
];
const DEFAULT_ROW_CM = 0.8;
const form = reactive({ cm: 0, rule: "atLeast" as DocxHeightRule });
const busy = ref(false);

const dialog = computed(() => props.table.sizeDialog.value);
const kind = computed(() => dialog.value?.kind ?? "col");
const edit = computed(() => {
  const d = dialog.value;
  if (!d) return null;
  return d.kind === "col" ? columnWidthFromCm(d.target, form.cm) : rowHeightEdit(d.target, form.rule, form.cm);
});
/** The 1-based columns or rows the number is for, as "3" or "2-4". */
const subject = computed(() => {
  const d = dialog.value;
  if (!d) return "";
  const [from, count] = d.kind === "col" ? [d.target.colRange.col, 1] : [d.target.rowRange.row, d.target.rowRange.rows];
  return count > 1 ? `${from + 1}-${from + count}` : `${from + 1}`;
});

watch(dialog, (d) => {
  if (!d) return;
  // A column opens with its width in the file; a row has no readout, so it starts from a usual height.
  form.cm = d.kind === "col" ? twipsToCm(d.target.grid[d.target.colRange.col] ?? 0) || DEFAULT_ROW_CM : DEFAULT_ROW_CM;
  form.rule = "atLeast";
});

function num(e: Event): number {
  return Number.parseFloat((e.target as HTMLInputElement).value.replace(",", "."));
}

async function submit() {
  const e = edit.value;
  if (!e || busy.value) return;
  busy.value = true;
  try {
    await props.table.applySize(e);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <Dialog :open="!!dialog" @update:open="(o: boolean) => !o && table.closeSize()">
    <DialogContent :show-close="false" data-testid="word-table-size" class="ao:max-w-xs! ao:w-[calc(100vw-2rem)]! ao:gap-3! ao:p-5! ao:bg-card! ao:text-foreground!" @keydown.enter.prevent="submit">
      <div class="ao:flex ao:items-center ao:gap-2">
        <DialogTitle as="h2" class="ao:m-0! ao:text-base! ao:font-semibold!">{{ t(kind === "col" ? "wtbl_col_width" : "wtbl_row_height") }}</DialogTitle>
        <HelpTip :text="t(kind === 'col' ? 'wtbl_col_width_tip' : 'wtbl_row_height_tip')" testid="word-table-size-help" side="bottom" />
      </div>
      <DialogDescription class="ao:sr-only!">{{ t(kind === "col" ? "wtbl_col_width" : "wtbl_row_height") }}</DialogDescription>

      <label v-if="kind === 'row'" class="wts-row">
        <span>{{ t("wtbl_height_rule") }}</span>
        <select v-model="form.rule" data-testid="word-table-size-rule">
          <option v-for="[v, key] in RULES" :key="v" :value="v">{{ t(key) }}</option>
        </select>
      </label>
      <label v-if="kind === 'col' || form.rule !== 'auto'" class="wts-row">
        <span>{{ t(kind === "col" ? "wtbl_size_col_n" : "wtbl_size_row_n", { n: subject }) }}</span>
        <span class="ao:flex ao:items-center ao:gap-1">
          <input type="number" min="0.1" step="0.1" :value="form.cm" data-testid="word-table-size-value" @input="form.cm = num($event)" />
          <!-- i18n-ignore: the unit -->
          <span>cm</span>
        </span>
      </label>

      <div class="ao:flex ao:justify-end ao:gap-2 ao:pt-1">
        <button type="button" class="wts-btn" data-testid="word-table-size-cancel" @click="table.closeSize()">{{ t("sheet_pdf_cancel") }}</button>
        <button type="button" class="wts-btn primary" :disabled="!edit || busy" data-testid="word-table-size-apply" @click="submit">{{ t("wpage_apply") }}</button>
      </div>
    </DialogContent>
  </Dialog>
</template>

<style scoped>
.wts-row { display: flex; align-items: center; justify-content: space-between; gap: 12px; font-size: 13px; }
.wts-row select, .wts-row input { background: var(--ao-color-muted); border: 1px solid var(--ao-color-border); border-radius: 6px; padding: 3px 6px; font-size: 13px; color: var(--ao-color-foreground); }
.wts-row input[type="number"] { width: 72px; }
.wts-btn { padding: 4px 14px; border-radius: 6px; border: 1px solid var(--ao-color-border); font-size: 13px; color: var(--ao-color-foreground); }
.wts-btn.primary { background: var(--ao-color-foreground); color: var(--ao-color-card); border-color: transparent; }
.wts-btn:disabled { opacity: 0.5; }
</style>
