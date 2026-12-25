<script setup lang="ts">
/**
 * The text typed on a slide (`useSlideHeld`) or the speaker notes (`useSlideNotes`) that were not
 * saved: why, what the file has now at their place, and what to do with them. Nothing is written until the user presses "Save".
 */
import { computed } from "vue";
import { Icon } from "../icon";
import { useSlidePort } from "./port";
import type { SlideTextKey } from "./slideMessages";
import { copyToClipboard } from "./slideClipboard";
import { reasonKey, type HeldView } from "./slideHeld";

const props = defineProps<{
  held: HeldView | null;
  /** The bar's words and test ids are about the speaker notes. */
  notes?: boolean;
  notify: (text: SlideTextKey, warn?: boolean) => void;
}>();
const emit = defineEmits<{ save: []; discard: [] }>();
const { t } = useSlidePort<SlideTextKey>();

/** Most characters of a text the bar shows. */
const SHOWN = 160;
const short = (s: string) => {
  const line = s.replace(/[\n\u000b]/g, " ");
  return line.length > SHOWN ? `${line.slice(0, SHOWN)}…` : line;
};

const id = computed(() => (props.notes ? "slides-notes-held" : "slides-held"));
const state = computed(() => props.held?.place?.state ?? null);
/** The file has other text at the place now: saving replaces it. */
const theirs = computed(() => {
  const p = props.held?.place;
  return p?.state === "changed" ? p.text : null;
});
const why = computed(() => {
  const h = props.held;
  if (!h) return "";
  if (state.value === "gone") return t("slides_held_gone", { text: short(h.text) });
  if (theirs.value !== null) return theirs.value ? t("slides_held_changed", { text: short(theirs.value) }) : t("slides_held_changed_empty");
  return t(reasonKey(h.reason));
});

async function copy() {
  const text = props.held?.text.replace(/\u000b/g, "\n");
  if (text === undefined) return;
  if (await copyToClipboard(text)) props.notify("code_copied");
  else props.notify("office_kept_copy_failed", true);
}
</script>

<template>
  <div v-if="held" class="slide-held" role="alert" :data-testid="id" :data-state="state">
    <Icon icon="mdi:alert-outline" width="16" class="slide-held-icon" />
    <span class="slide-held-text">
      <strong>{{ t(notes ? "slides_held_notes_title" : "slides_held_title", { slide: held.slide + 1 }) }}</strong>
      <span :data-testid="`${id}-why`">{{ why }}</span>
      <span v-if="held.more" :data-testid="`${id}-more`">{{ t("slides_held_more", { count: held.more }) }}</span>
    </span>
    <!-- The keyboard stays where it is, as with the format bar. -->
    <button v-if="state && state !== 'gone'" type="button" class="slide-held-btn primary" :disabled="held.busy" :data-testid="`${id}-save`" @mousedown.prevent @click="emit('save')">
      {{ theirs === null ? t("slides_held_save") : t("slides_held_replace") }}
    </button>
    <button type="button" class="slide-held-btn" :data-testid="`${id}-copy`" @mousedown.prevent @click="copy">{{ t("office_kept_copy") }}</button>
    <button type="button" class="slide-held-btn" :data-testid="`${id}-discard`" @mousedown.prevent @click="emit('discard')">{{ t("slides_held_discard") }}</button>
  </div>
</template>

<style scoped>
.slide-held {
  display: flex;
  flex: 0 0 auto;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding: 6px 12px;
  border-bottom: 1px solid var(--ao-color-border);
  background: var(--ao-color-card);
  color: var(--ao-color-foreground);
  font-size: 12px;
}

.slide-held-icon {
  flex: 0 0 auto;
  color: var(--ao-color-warning-strong);
}

.slide-held-text {
  display: flex;
  flex: 1 1 260px;
  flex-wrap: wrap;
  gap: 0 6px;
  min-width: 0;
  overflow-wrap: anywhere;
}

.slide-held-btn {
  height: 26px;
  padding: 0 10px;
  border: 1px solid var(--ao-color-border);
  border-radius: 6px;
  color: var(--ao-color-foreground);
  white-space: nowrap;
}

.slide-held-btn:hover {
  background: var(--ao-color-muted);
}

.slide-held-btn:disabled {
  opacity: 0.4;
  pointer-events: none;
}

.slide-held-btn.primary {
  border-color: var(--ao-color-primary);
  font-weight: 600;
}
</style>
