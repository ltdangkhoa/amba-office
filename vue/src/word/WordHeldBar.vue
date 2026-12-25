<script setup lang="ts">
/**
 * The text typed in a paragraph that was not saved (`typingHeld`): the text itself, why, and what to
 * do with it. Nothing is written until the user presses "Save", which is there only while the file
 * still has the paragraph as it was.
 */
import { computed, ref, watch } from "vue";
import { Icon } from "../icon";
import { useWordPort } from "./port";
import type { WordTextKey } from "./wordMessages";
import type { useWordEditor } from "./useWordEditor";
import type { HeldReason } from "./typingHeld";

const props = defineProps<{ editor: ReturnType<typeof useWordEditor> }>();
const { t } = useWordPort<WordTextKey>();

/** Most characters of the file's text the bar shows. */
const SHOWN = 160;
/** Most texts of several places it shows. */
const PLACES = 5;
const WHY: Record<HeldReason, WordTextKey> = { conflict: "word_held_conflict", busy: "word_held_busy", failed: "word_held_failed", refused: "word_held_refused" };

const bar = computed(() => props.editor.held?.value ?? null);
const held = computed(() => bar.value?.view.value ?? null);
const why = computed(() => {
  const h = held.value;
  if (!h) return "";
  if (h.several) return t("word_held_several");
  if (h.place?.state === "gone") return t("word_held_gone");
  if (h.place?.state !== "changed") return t(WHY[h.reason]);
  const { text } = h.place;
  return text ? t("word_held_changed", { text: text.length > SHOWN ? `${text.slice(0, SHOWN)}…` : text }) : t("word_held_changed_empty");
});

const shown = computed(() => {
  const { text = "", lines = [] } = held.value ?? {};
  if (lines.length < 2) return text;
  const more = lines.length - PLACES;
  return [...lines.slice(0, PLACES), ...(more > 0 ? [t("word_held_more", { n: more })] : [])].join("\n");
});

// A long text shows its end, where the keys go.
const textRef = ref<HTMLElement | null>(null);
watch(
  shown,
  () => textRef.value && (textRef.value.scrollTop = textRef.value.scrollHeight),
  { flush: "post", immediate: true },
);

async function copy() {
  if (!held.value) return;
  try {
    await navigator.clipboard.writeText(held.value.text);
    props.editor.notify("code_copied");
  } catch {
    props.editor.notify("office_kept_copy_failed", true);
  }
}
</script>

<template>
  <div v-if="held" class="word-held" role="alert" data-testid="word-held" :data-state="held.place?.state">
    <Icon icon="mdi:alert-outline" width="16" class="word-held-icon" />
    <span class="word-held-why">
      <strong>{{ t("word_held_title") }}</strong>
      <span data-testid="word-held-why">{{ why }}</span>
    </span>
    <!-- The keyboard stays in the text, as with the format bar. -->
    <button v-if="held.place?.state === 'same' && !held.several" type="button" class="word-held-btn primary" :disabled="held.sending || editor.readOnly.value || editor.saving.value" data-testid="word-held-save" @mousedown.prevent @click="bar?.save()">{{ t("word_held_save") }}</button>
    <button type="button" class="word-held-btn" data-testid="word-held-copy" @mousedown.prevent @click="copy">{{ t("office_kept_copy") }}</button>
    <button type="button" class="word-held-btn" :disabled="editor.saving.value" data-testid="word-held-discard" @mousedown.prevent @click="bar?.discard()">{{ t("word_held_discard") }}</button>
    <p ref="textRef" class="word-held-text" data-testid="word-held-text">{{ shown }}</p>
  </div>
</template>

<style scoped>
.word-held {
  display: flex;
  flex: 0 0 auto;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 8px;
  padding: 6px 12px;
  border-bottom: 1px solid var(--ao-color-border);
  background: var(--ao-color-card);
  color: var(--ao-color-foreground);
  font-size: 12px;
}

.word-held-icon {
  flex: 0 0 auto;
  color: var(--ao-color-warning-strong);
}

.word-held-why {
  display: flex;
  flex: 1 1 260px;
  flex-wrap: wrap;
  gap: 0 6px;
  min-width: 0;
  overflow-wrap: anywhere;
}

.word-held-text {
  flex: 1 0 100%;
  max-height: 120px;
  margin: 0;
  overflow-y: auto;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}

.word-held-btn {
  height: 26px;
  padding: 0 10px;
  border: 1px solid var(--ao-color-border);
  border-radius: 6px;
  color: var(--ao-color-foreground);
  white-space: nowrap;
}

.word-held-btn:hover {
  background: var(--ao-color-muted);
}

.word-held-btn:disabled {
  opacity: 0.4;
  pointer-events: none;
}

.word-held-btn.primary {
  border-color: var(--ao-color-primary);
  font-weight: 600;
}
</style>
