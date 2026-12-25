<script setup lang="ts">
/**
 * The grid's load states: a veil with a spinner over the grid while a sheet
 * opens for longer than 300 ms (it hides the previous sheet's last frame), the open's error, and
 * a small non-blocking pill while a large sheet's whole read still runs after its head is shown.
 */
import { HelpTip } from "../help-tip";
import { Icon } from "../icon";
import type { SheetTextKey, SheetTextParams } from "./sheetEditPorts";

defineProps<{
  opening: boolean;
  reading: boolean;
  error: string | null;
  /** The host's texts. */
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
}>();
</script>

<template>
  <div v-if="opening" class="sheet-loading" role="status" aria-live="polite" data-testid="canvas-sheet-loading">
    <div class="sheet-loading-pill">
      <Icon icon="mdi:loading" width="16" class="sheet-loading-spin" />
      <span>{{ text("canvas_loading") }}</span>
    </div>
  </div>
  <div v-else-if="error" class="sheet-loading-error">{{ text("canvas_error", { error }) }}</div>
  <div v-if="reading && !opening" class="sheet-reading" role="status" data-testid="canvas-sheet-reading">
    <Icon icon="mdi:loading" width="12" class="sheet-loading-spin" />
    <span>{{ text("canvas_reading_whole") }}</span>
    <HelpTip :text="text('canvas_reading_whole_tip')" side="top" testid="canvas-sheet-reading-help" />
  </div>
</template>

<style scoped>
.sheet-loading {
  position: absolute;
  inset: 0;
  z-index: 15;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding-top: 48px;
  background: color-mix(in srgb, var(--ao-color-card) 70%, transparent);
}

.sheet-loading-pill,
.sheet-loading-error,
.sheet-reading {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  color: var(--ao-color-foreground);
  background: var(--ao-color-card);
  border: 1px solid var(--ao-color-border);
  border-radius: 6px;
}

.sheet-loading-pill {
  padding: 8px 12px;
  box-shadow: 0 6px 20px rgb(0 0 0 / 18%);
}

.sheet-loading-error {
  position: absolute;
  top: 32px;
  left: 50%;
  transform: translateX(-50%);
  padding: 4px 10px;
  color: var(--ao-color-destructive);
}

.sheet-reading {
  position: absolute;
  right: 12px;
  bottom: 18px;
  z-index: 15;
  gap: 6px;
  padding: 3px 8px;
  color: var(--ao-color-muted-foreground);
  box-shadow: 0 2px 8px rgb(0 0 0 / 12%);
}

.sheet-loading-spin {
  animation: sheet-loading-spin 0.9s linear infinite;
  color: var(--ao-color-primary);
}

@keyframes sheet-loading-spin {
  to {
    transform: rotate(360deg);
  }
}
</style>
