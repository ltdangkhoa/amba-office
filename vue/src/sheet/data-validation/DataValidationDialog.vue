<script setup lang="ts">
/**
 * Data validation: what the selected cells may hold, the message shown while one is selected, and what a value that
 * is not allowed does. Mount it while the host's `open` is set. Esc closes it.
 */
import { COND_OPERATORS, DATA_KINDS, dataCompares, dataHasTwo, dataRuleReady, dataRuleSays, newDataRule, type DataRule } from "amba-office-render";
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { HelpTip } from "../../help-tip";
import { useOfficeI18n } from "../../i18n";
import type { DataValidationPort } from "./dataValidation";

const props = defineProps<{ validation: DataValidationPort; disabled?: boolean }>();
const emit = defineEmits<{
  /** The dialog closed: the host may focus its grid again. */
  (e: "done"): void;
}>();
const { t } = useOfficeI18n();
const box = ref<HTMLElement | null>(null);
const rule = ref<DataRule>(newDataRule());
const range = ref("");
/** All the cells with the rule of the active one, in place of the selected ones. */
const all = ref(false);
const busy = ref(false);

const start = computed(() => props.validation.start.value);
const found = computed(() => start.value?.found ?? null);
const others = computed(() => !!found.value && found.value.range !== start.value?.range);
const two = computed(() => dataHasTwo(rule.value));
const off = computed(() => busy.value || props.disabled || !start.value);
const ready = computed(() => !off.value && !!range.value.trim() && dataRuleReady(rule.value) && (!!found.value || dataRuleSays(rule.value)));
const hint = computed(() => {
  const k = rule.value.kind;
  return k === "list" ? t("dv_list_hint") : k === "custom" ? "=LEN(A1)=5" : undefined;
});

watch(
  start,
  (s) => {
    if (!s) return;
    rule.value = { ...(s.found?.rule ?? newDataRule()) };
    range.value = s.range;
    all.value = false;
    void nextTick(() => box.value?.querySelector<HTMLElement>("select")?.focus({ preventScroll: true }));
  },
  { immediate: true },
);
/** What is typed for one kind is nothing for another. */
function setKind() {
  rule.value.formula1 = "";
  rule.value.formula2 = "";
}
function setAll() {
  if (start.value) range.value = all.value && found.value ? found.value.range : start.value.range;
}

async function write(next: DataRule | null) {
  if (off.value) return;
  busy.value = true;
  try {
    await props.validation.save(range.value, next);
  } finally {
    busy.value = false;
  }
  if (!props.validation.open.value) emit("done");
}
function ok() {
  if (ready.value) void write(dataRuleSays(rule.value) ? { ...rule.value } : null);
}
function close() {
  props.validation.close();
  emit("done");
}
function onKey(e: KeyboardEvent) {
  e.stopPropagation();
  if (e.isComposing) return;
  if (e.key === "Escape") {
    e.preventDefault();
    close();
  } else if (e.key === "Enter" && e.target instanceof HTMLInputElement) {
    e.preventDefault();
    ok();
  }
}
onMounted(() => nextTick(() => start.value || box.value?.focus({ preventScroll: true })));

const STYLES = ["stop", "warning", "information"] as const;
const ROW = "ao:flex ao:items-center ao:gap-2 ao:flex-wrap";
const NAME = "ao:w-20 ao:shrink-0";
const FIELD = "ao:flex-1 ao:min-w-[80px] ao:py-[2px] ao:px-[4px] ao:text-[13px] ao:text-foreground ao:bg-card ao:border ao:border-border ao:rounded-[4px]";
const CHECK = "ao:flex ao:items-center ao:gap-[4px]";
const MORE = "ao:flex ao:flex-col ao:gap-[6px] ao:pt-[6px]";
const BTN = "ao:py-[2px] ao:px-[10px] ao:text-[12px] ao:border ao:rounded-[4px] ao:disabled:opacity-50";
</script>

<template>
  <div
    ref="box"
    tabindex="-1"
    class="canvas-dv-dialog ao:absolute ao:top-[40px] ao:right-[24px] ao:z-20 ao:flex ao:flex-col ao:gap-[8px] ao:w-[440px] ao:max-w-[94%] ao:max-h-[80%] ao:overflow-y-auto ao:py-[10px] ao:px-[12px] ao:text-[13px] ao:outline-none ao:bg-card ao:text-foreground ao:border ao:border-border ao:rounded-[6px] ao:[box-shadow:0_6px_20px_rgb(0_0_0/18%)]"
    role="dialog"
    :aria-label="t('dv_title')"
    :aria-busy="!start && !validation.failed.value"
    data-testid="canvas-dv-dialog"
    @keydown="onKey"
  >
    <div class="ao:flex ao:items-center ao:gap-1 ao:font-medium">{{ t("dv_title") }}<HelpTip :text="t('dv_tip')" testid="canvas-dv-help" side="bottom" /></div>
    <p v-if="validation.failed.value" role="alert" class="ao:m-0">{{ t("dv_failed") }}</p>

    <template v-if="start">
      <label :class="ROW">
        <span :class="NAME">{{ t("dv_allow") }}</span>
        <select v-model="rule.kind" :class="FIELD" data-testid="canvas-dv-kind" @change="setKind">
          <option v-for="k in DATA_KINDS" :key="k" :value="k">{{ t(`dv_kind_${k}`) }}</option>
        </select>
      </label>
      <div v-if="dataCompares(rule.kind)" :class="ROW">
        <select v-model="rule.operator" :class="FIELD" :aria-label="t('cf_compare')" data-testid="canvas-dv-operator">
          <option v-for="x in COND_OPERATORS" :key="x" :value="x">{{ t(`cf_op_${x}`) }}</option>
        </select>
        <input v-model="rule.formula1" type="text" spellcheck="false" :class="FIELD" :aria-label="t(two ? 'cf_from' : 'cf_value')" :placeholder="t(two ? 'cf_from' : 'cf_value')" data-testid="canvas-dv-a" />
        <input v-if="two" v-model="rule.formula2" type="text" spellcheck="false" :class="FIELD" :aria-label="t('cf_to')" :placeholder="t('cf_to')" data-testid="canvas-dv-b" />
      </div>
      <label v-else-if="rule.kind !== 'any'" :class="ROW">
        <span :class="NAME">{{ t(rule.kind === "list" ? "dv_source" : "cf_formula") }}</span>
        <input v-model="rule.formula1" type="text" spellcheck="false" :class="FIELD" :placeholder="hint" data-testid="canvas-dv-a" />
      </label>
      <div v-if="rule.kind !== 'any'" :class="ROW">
        <span :class="NAME"></span>
        <label :class="CHECK"><input v-model="rule.allowBlank" type="checkbox" data-testid="canvas-dv-blank" />{{ t("dv_blank") }}</label>
        <label v-if="rule.kind === 'list'" :class="CHECK"><input v-model="rule.dropdown" type="checkbox" data-testid="canvas-dv-arrow" />{{ t("dv_arrow") }}</label>
      </div>

      <details :open="!!(found?.rule.prompt || found?.rule.promptTitle)" data-testid="canvas-dv-input">
        <summary class="ao:cursor-pointer">{{ t("dv_input") }}</summary>
        <div :class="MORE">
          <label :class="CHECK"><input v-model="rule.showInput" type="checkbox" data-testid="canvas-dv-show-input" />{{ t("dv_show_input") }}</label>
          <input v-model="rule.promptTitle" type="text" maxlength="32" :class="FIELD" :aria-label="t('dv_message_title')" :placeholder="t('dv_message_title')" data-testid="canvas-dv-prompt-title" />
          <textarea v-model="rule.prompt" rows="2" maxlength="255" :class="FIELD" :aria-label="t('dv_message')" :placeholder="t('dv_message')" data-testid="canvas-dv-prompt"></textarea>
        </div>
      </details>
      <details v-if="rule.kind !== 'any'" :open="!!(found?.rule.error || found?.rule.errorTitle)" data-testid="canvas-dv-alert">
        <summary class="ao:cursor-pointer">{{ t("dv_alert") }}</summary>
        <div :class="MORE">
          <label :class="CHECK"><input v-model="rule.showError" type="checkbox" data-testid="canvas-dv-show-error" />{{ t("dv_show_error") }}</label>
          <select v-model="rule.errorStyle" :class="FIELD" :aria-label="t('dv_alert')" :disabled="!rule.showError" data-testid="canvas-dv-style">
            <option v-for="x in STYLES" :key="x" :value="x">{{ t(`dv_style_${x}`) }}</option>
          </select>
          <input v-model="rule.errorTitle" type="text" maxlength="32" :class="FIELD" :aria-label="t('dv_message_title')" :placeholder="t('dv_message_title')" data-testid="canvas-dv-error-title" />
          <textarea v-model="rule.error" rows="2" maxlength="255" :class="FIELD" :aria-label="t('dv_message')" :placeholder="t('dv_message')" data-testid="canvas-dv-error"></textarea>
        </div>
      </details>

      <label :class="ROW">
        <span :class="NAME">{{ t("cf_range") }}</span>
        <input v-model="range" type="text" spellcheck="false" :class="FIELD" data-testid="canvas-dv-range" />
      </label>
      <label v-if="others" :class="CHECK"><input v-model="all" type="checkbox" data-testid="canvas-dv-all" @change="setAll" />{{ t("dv_all") }}</label>
    </template>

    <div :class="[ROW, 'ao:justify-end ao:pt-1']">
      <button v-if="found" type="button" :class="[BTN, 'ao:border-border ao:mr-auto']" :disabled="off || !range.trim()" data-testid="canvas-dv-clear" @click="write(null)">{{ t("dv_clear") }}</button>
      <button type="button" :class="[BTN, 'ao:border-border']" data-testid="canvas-dv-cancel" @click="close">{{ t("filter_cancel") }}</button>
      <button type="button" :class="[BTN, 'primary ao:bg-primary ao:text-white ao:border-primary']" :disabled="!ready" data-testid="canvas-dv-ok" @click="ok">{{ t("filter_ok") }}</button>
    </div>
  </div>
</template>
