<script setup lang="ts">
/**
 * "Export PDF" of the slide view: a toolbar button that asks the host to export the
 * deck (`pptx_export_pdf`, written by the Rust runtime through `amba_office::pptx_layout::pdf`)
 * and a small options menu with "Include speaker notes" (A4 notes pages). The choice is a
 * convenience the host remembers.
 */
import { onBeforeUnmount, ref, watch } from "vue";
import { Icon } from "../icon";
import { HelpTip } from "../help-tip";
import { useSlidePort } from "./port";
import type { SlideTextKey } from "./slideMessages";

const props = defineProps<{ exporting?: boolean }>();
const emit = defineEmits<{ (e: "export", opts: { notes: boolean }): void }>();
const { t, setting } = useSlidePort<SlideTextKey>();

const notes = ref(setting.load("pdfNotes") === "1");
const open = ref(false);
const rootRef = ref<HTMLElement | null>(null);

watch(notes, (v) => setting.save("pdfNotes", v ? "1" : "0"));

function onOutside(e: PointerEvent) {
  if (rootRef.value && !rootRef.value.contains(e.target as Node)) open.value = false;
}
watch(open, (v) => {
  if (v) window.addEventListener("pointerdown", onOutside, true);
  else window.removeEventListener("pointerdown", onOutside, true);
});
onBeforeUnmount(() => window.removeEventListener("pointerdown", onOutside, true));

function run() {
  open.value = false;
  if (!props.exporting) emit("export", { notes: notes.value });
}

defineExpose({ run, notes });
</script>

<template>
  <span ref="rootRef" class="sep-wrap" @keydown.escape.stop="open = false">
    <button
      type="button"
      class="sdv-btn"
      :title="notes ? `${t('slides_export_pdf')} · ${t('slides_export_pdf_notes')}` : t('slides_export_pdf')"
      :aria-label="t('slides_export_pdf')"
      :disabled="exporting"
      data-testid="slides-export-pdf"
      @click="run"
    >
      <Icon :icon="exporting ? 'mdi:loading' : 'mdi:file-pdf-box'" :class="{ spin: exporting }" width="16" />
    </button>
    <button
      type="button"
      class="sdv-btn sep-caret"
      :class="{ active: open }"
      :title="t('slides_export_pdf_options')"
      :aria-label="t('slides_export_pdf_options')"
      :aria-expanded="open"
      data-testid="slides-export-pdf-options"
      @click="open = !open"
    >
      <Icon icon="mdi:chevron-down" width="12" />
    </button>
    <div v-if="open" class="sep-menu" role="menu" data-testid="slides-export-pdf-menu">
      <label class="sep-row">
        <input v-model="notes" type="checkbox" data-testid="slides-export-notes" />
        <span>{{ t("slides_export_pdf_notes") }}</span>
        <HelpTip :text="t('slides_export_pdf_tip')" side="bottom" />
      </label>
      <button type="button" class="sep-go" data-testid="slides-export-pdf-go" :disabled="exporting" @click="run">
        <Icon icon="mdi:file-pdf-box" width="14" />
        {{ t("slides_export_pdf") }}
      </button>
    </div>
  </span>
</template>

<style scoped>
.sep-wrap {
  position: relative;
  display: inline-flex;
  align-items: center;
}

.sdv-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border-radius: 6px;
  color: var(--ao-color-muted-foreground);
}

.sdv-btn:hover, .sdv-btn.active {
  color: var(--ao-color-foreground);
  background: var(--ao-color-muted);
}

.sdv-btn:disabled {
  opacity: 0.4;
  pointer-events: none;
}

.sep-caret {
  width: 16px;
  margin-left: -2px;
}

.sep-menu {
  position: absolute;
  top: 100%;
  right: 0;
  z-index: 20;
  margin-top: 4px;
  min-width: 220px;
  padding: 8px;
  border: 1px solid var(--ao-color-border);
  border-radius: 8px;
  background: var(--ao-color-card);
  color: var(--ao-color-foreground);
  box-shadow: 0 10px 30px rgba(0, 0, 0, 0.12);
  display: flex;
  flex-direction: column;
  gap: 8px;
  font-size: 12px;
}

[data-theme=dark] .sep-menu,
.dark .sep-menu {
  box-shadow: 0 10px 30px rgba(0, 0, 0, 0.5);
}

.sep-row {
  display: flex;
  align-items: center;
  gap: 6px;
  cursor: pointer;
  white-space: nowrap;
}

.sep-row input {
  accent-color: var(--ao-color-primary);
}

.sep-go {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  padding: 4px 8px;
  border-radius: 6px;
  background: var(--ao-color-muted);
  color: var(--ao-color-foreground);
}

.sep-go:hover {
  background: var(--ao-color-border);
}

.sep-go:disabled {
  opacity: 0.4;
  pointer-events: none;
}

.spin {
  animation: sep-spin 1s linear infinite;
}

@keyframes sep-spin {
  to {
    transform: rotate(360deg);
  }
}
</style>
