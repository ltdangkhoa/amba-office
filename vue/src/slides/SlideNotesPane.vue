<script setup lang="ts">
/**
 * The speaker notes under the slide canvas: a plain-text editor for the user of a deck, the
 * read-only text for everything else. What is typed and when it is saved: `useSlideNotes`.
 */
import { onBeforeUnmount } from "vue";
import { useSlidePort } from "./port";
import type { SlideTextKey } from "./slideMessages";
import type { useSlideNotes } from "./useSlideNotes";

const props = defineProps<{
  typed: ReturnType<typeof useSlideNotes>;
  /** The notes as the deck has them. */
  notes: string;
  /** The deck is one the user may edit. */
  editable: boolean;
  /** Another writer has the file: the notes are read-only for now, except text that waits already. */
  readOnly: boolean;
}>();

const { t } = useSlidePort<SlideTextKey>();
onBeforeUnmount(() => props.typed.onHide());
</script>

<template>
  <div class="sdv-notes" data-testid="slides-notes">
    <div class="sdv-notes-title">{{ t("slides_notes") }}</div>
    <textarea
      v-if="editable"
      :key="typed.open.value.id"
      class="sdv-notes-input"
      rows="3"
      :value="typed.open.value.text"
      :readonly="readOnly && !typed.open.value.held"
      :placeholder="t('slides_notes_placeholder')"
      :aria-label="t('slides_notes_label')"
      data-testid="slides-notes-input"
      @input="typed.onInput(($event.target as HTMLTextAreaElement).value)"
      @compositionstart="typed.onCompositionStart"
      @compositionend="typed.onCompositionEnd"
      @blur="typed.onBlur"
    ></textarea>
    <template v-else>
      <p v-if="notes" class="sdv-notes-text" data-testid="slides-notes-text">{{ notes }}</p>
      <p v-else class="sdv-notes-empty">{{ t("slides_no_notes") }}</p>
    </template>
  </div>
</template>

<style scoped>
.sdv-notes {
  flex: 0 0 auto;
  max-height: 30%;
  overflow-y: auto;
  padding: 8px 12px;
  border-top: 1px solid var(--ao-color-border);
  background: var(--ao-color-card);
  font-size: 13px;
}

.sdv-notes-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--ao-color-muted-foreground);
  margin-bottom: 4px;
}

.sdv-notes-input {
  display: block;
  width: 100%;
  min-height: 56px;
  resize: vertical;
  padding: 4px 6px;
  border: 1px solid var(--ao-color-border);
  border-radius: 6px;
  background: var(--ao-color-muted);
  color: var(--ao-color-foreground);
  font: inherit;
}

.sdv-notes-input:focus {
  outline: none;
  border-color: var(--ao-color-primary);
}

.sdv-notes-input[readonly] {
  opacity: 0.7;
}

.sdv-notes-text {
  white-space: pre-wrap;
  margin: 0;
}

.sdv-notes-empty {
  margin: 0;
  font-size: 12px;
  color: var(--ao-color-muted-foreground);
}
</style>
