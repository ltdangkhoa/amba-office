<script setup lang="ts">
/**
 * "Paragraph indents" of the Word page view: left and right indents and the special first-line
 * or hanging indent of the paragraphs the selection touches, in centimetres. Opens from the
 * spacing menu with the readout's values; "Apply" writes the changed values as one format
 * action (one undo step).
 */
import { reactive, ref, watch } from "vue";
import { HelpTip } from "../help-tip";
import { useWordPort } from "./port";
import type { WordTextKey } from "./wordMessages";
import { indentChange, indentForm, indentValid, type IndentForm } from "./paragraphIndent";
import type { useWordFormat } from "./useWordFormat";

const props = defineProps<{ fmt: ReturnType<typeof useWordFormat> }>();
const {
  t,
  dialog: { Dialog, DialogContent, DialogDescription, DialogTitle },
} = useWordPort<WordTextKey>();

let start: IndentForm = indentForm(null);
const form = reactive<IndentForm>({ ...start });
const busy = ref(false);

watch(
  () => props.fmt.indentOpen.value,
  (open) => {
    if (!open) return;
    start = indentForm(props.fmt.format.value);
    Object.assign(form, start);
  },
);

function num(e: Event): number {
  return Number.parseFloat((e.target as HTMLInputElement).value.replace(",", "."));
}

function close() {
  props.fmt.indentOpen.value = false;
}

async function submit() {
  if (!indentValid(form) || busy.value) return;
  const change = indentChange(start, form);
  if (!change) return close();
  busy.value = true;
  try {
    if (await props.fmt.apply(change, false)) close();
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <Dialog :open="fmt.indentOpen.value" @update:open="(o: boolean) => !o && close()">
    <DialogContent :show-close="false" data-testid="word-para-dialog" class="ao:max-w-sm! ao:w-[calc(100vw-2rem)]! ao:gap-3! ao:p-5! ao:bg-card! ao:text-foreground!" @keydown.enter.prevent="submit">
      <div class="ao:flex ao:items-center ao:gap-2">
        <DialogTitle as="h2" class="ao:m-0! ao:text-base! ao:font-semibold!">{{ t("wpara_title") }}</DialogTitle>
        <HelpTip :text="t('wpara_help')" testid="word-para-help" side="bottom" />
      </div>
      <DialogDescription class="ao:sr-only!">{{ t("wpara_title") }}</DialogDescription>
      <label class="wpd-row">
        <span>{{ t("wpara_left") }}</span>
        <input type="number" step="0.01" :value="form.left" data-testid="word-para-left" @input="form.left = num($event)" />
      </label>
      <label class="wpd-row">
        <span>{{ t("wpara_right") }}</span>
        <input type="number" step="0.01" :value="form.right" data-testid="word-para-right" @input="form.right = num($event)" />
      </label>
      <label class="wpd-row">
        <span>{{ t("wpara_special") }}</span>
        <select v-model="form.special" data-testid="word-para-special">
          <option value="none">{{ t("wpara_special_none") }}</option>
          <option value="firstLine">{{ t("wpara_first_line") }}</option>
          <option value="hanging">{{ t("wpara_hanging") }}</option>
        </select>
      </label>
      <label v-if="form.special !== 'none'" class="wpd-row">
        <span>{{ t("wpara_by") }}</span>
        <input type="number" min="0" step="0.01" :value="form.by" data-testid="word-para-by" @input="form.by = num($event)" />
      </label>
      <div class="ao:flex ao:justify-end ao:gap-2 ao:pt-1">
        <button type="button" class="wpd-btn" data-testid="word-para-cancel" @click="close">{{ t("sheet_pdf_cancel") }}</button>
        <button type="button" class="wpd-btn primary" :disabled="!indentValid(form) || busy" data-testid="word-para-apply" @click="submit">{{ t("wpage_apply") }}</button>
      </div>
    </DialogContent>
  </Dialog>
</template>

<style scoped>
.wpd-row { display: flex; align-items: center; justify-content: space-between; gap: 12px; font-size: 13px; }
.wpd-row select, .wpd-row input { background: var(--ao-color-muted); border: 1px solid var(--ao-color-border); border-radius: 6px; padding: 3px 6px; font-size: 13px; color: var(--ao-color-foreground); }
.wpd-row input { width: 84px; }
.wpd-btn { padding: 4px 14px; border-radius: 6px; border: 1px solid var(--ao-color-border); font-size: 13px; color: var(--ao-color-foreground); }
.wpd-btn.primary { background: var(--ao-color-foreground); color: var(--ao-color-card); border-color: transparent; }
.wpd-btn:disabled { opacity: 0.5; }
</style>
