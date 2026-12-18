<script setup lang="ts">
/**
 * "More number formats": the user types an Excel number format code and sees the active cell
 * under it at once (the host formats it, so dates, locale and sections match the grid). Enter
 * applies, Esc closes; a code the host's `codeProblem` refuses (empty, an unclosed quote) is not
 * applied and the dialog says why.
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { HelpTip } from "../help-tip";
import { useOfficeI18n } from "../i18n";
import type { NumberFormatPreview, NumberFormatProblem } from "./gridControls";

const props = defineProps<{
  /** The active cell's current code. */
  initial: string;
  /** Formats the active cell (or a sample number when it is empty) with `code`; null shows nothing. */
  preview: (code: string) => Promise<NumberFormatPreview | null>;
  /** Why `code` cannot be applied, or null when it can. */
  codeProblem: (code: string) => NumberFormatProblem | null;
}>();
const emit = defineEmits<{ (e: "apply", code: string): void; (e: "cancel"): void }>();
const { t } = useOfficeI18n();

const code = ref(props.initial);
const input = ref<HTMLInputElement | null>(null);
const shown = ref<NumberFormatPreview | null>(null);

const problem = computed(() => props.codeProblem(code.value));

let seq = 0;
let timer: ReturnType<typeof setTimeout> | null = null;
watch(
  code,
  (c) => {
    if (timer) clearTimeout(timer);
    if (props.codeProblem(c)) {
      shown.value = null;
      return;
    }
    timer = setTimeout(async () => {
      const mine = ++seq;
      const p = await props.preview(c);
      if (mine === seq) shown.value = p;
    }, 80);
  },
  { immediate: true },
);

onMounted(() =>
  nextTick(() => {
    input.value?.focus();
    input.value?.select();
  }),
);
onBeforeUnmount(() => {
  if (timer) clearTimeout(timer);
});

function apply() {
  if (!problem.value) emit("apply", code.value);
}
function onKey(e: KeyboardEvent) {
  e.stopPropagation();
  if (e.key === "Enter") {
    e.preventDefault();
    apply();
  } else if (e.key === "Escape") {
    e.preventDefault();
    emit("cancel");
  }
}

const BTN = "canvas-numfmt-btn ao:py-[2px] ao:px-[10px] ao:text-[12px] ao:border ao:rounded-[4px] ao:disabled:opacity-50";
</script>

<template>
  <div
    class="canvas-numfmt-dialog ao:absolute ao:top-[40px] ao:left-1/2 ao:[transform:translateX(-50%)] ao:z-20 ao:flex ao:flex-col ao:gap-[6px] ao:min-w-[280px] ao:py-[10px] ao:px-[12px] ao:text-[13px] ao:bg-card ao:text-foreground ao:border ao:border-border ao:rounded-[6px] ao:[box-shadow:0_6px_20px_rgb(0_0_0/18%)]"
    role="dialog"
    :aria-label="t('number_format_title')"
    data-testid="canvas-numfmt-dialog"
    @keydown="onKey"
  >
    <div class="ao:flex ao:items-center ao:gap-1 ao:font-medium">
      {{ t("number_format_title") }}
      <HelpTip :text="t('number_format_tip')" testid="canvas-numfmt-help" side="bottom" />
    </div>
    <input
      ref="input"
      v-model="code"
      type="text"
      class="canvas-numfmt-input ao:py-[3px] ao:px-[6px] ao:font-mono ao:bg-background ao:border ao:border-border ao:rounded-[4px]"
      spellcheck="false"
      autocomplete="off"
      :aria-label="t('number_format_code')"
      data-testid="canvas-numfmt-input"
    />
    <div
      class="canvas-numfmt-preview ao:flex ao:gap-[8px] ao:items-baseline ao:min-h-[20px]"
      :class="{ 'bad ao:text-destructive ao:text-[12px]': problem }"
      data-testid="canvas-numfmt-preview"
    >
      <template v-if="problem">{{ t(problem === "empty" ? "number_format_empty" : "number_format_quote") }}</template>
      <template v-else-if="shown">
        <span class="muted ao:opacity-65 ao:text-[12px]">{{ t(shown.sample ? "number_format_sample" : "number_format_cell") }}</span>
        <strong data-testid="canvas-numfmt-text">{{ shown.text }}</strong>
      </template>
    </div>
    <div class="ao:flex ao:justify-end ao:gap-2 ao:pt-1">
      <button type="button" :class="[BTN, 'ao:border-border']" data-testid="canvas-numfmt-cancel" @click="emit('cancel')">{{ t("dialog_cancel") }}</button>
      <button type="button" :class="[BTN, 'primary ao:bg-primary ao:text-white ao:border-primary']" :disabled="!!problem" data-testid="canvas-numfmt-ok" @click="apply">{{ t("dialog_ok") }}</button>
    </div>
  </div>
</template>
