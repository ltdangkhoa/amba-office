<script setup lang="ts">
/**
 * A number in a Word dialog, with the signs of `WordPort.locale`; NaN while the text is none. Without a
 * `locale` it is the browser's number field, which has the signs of the browser.
 */
import { numbersOf, plainNumberText, readTyped } from "amba-office-render";
import { computed, ref, watch } from "vue";
import { useWordPort } from "./port";

/** `invalid`: what the dialog says of the number; default: it is none, or under `min`. */
const props = withDefaults(defineProps<{ min?: number; step: number; invalid?: boolean }>(), { invalid: undefined });
const model = defineModel<number>({ required: true });

const locale = useWordPort().locale?.();
/** The signs of when the dialog opened. */
const signs = locale === undefined ? null : numbersOf(locale);

const read = (s: string) => (signs ? readTyped(s, signs) ?? NaN : Number.parseFloat(s.replace(",", ".")));
const shown = (n: number) => (signs && Number.isFinite(n) ? plainNumberText(n, signs) : "");
const text = ref(shown(model.value));
/** A preset sets another number: `1,50` that is typed stays as it is. */
watch(model, (n) => {
  if (!Object.is(read(text.value), n)) text.value = shown(n);
});
const marked = computed(() => props.invalid ?? !(model.value >= (props.min ?? -Infinity)));

function typed(e: Event) {
  text.value = (e.target as HTMLInputElement).value;
  model.value = read(text.value);
}
</script>

<template>
  <input v-if="signs" class="word-num" inputmode="decimal" :value="text" :aria-invalid="marked || undefined" @input="typed" />
  <input v-else class="word-num" type="number" :min="min" :step="step" :value="model" @input="typed" />
</template>

<style scoped>
.word-num { width: 72px; }
.word-num[aria-invalid] { border-color: var(--ao-color-warning-strong) !important; }
</style>
