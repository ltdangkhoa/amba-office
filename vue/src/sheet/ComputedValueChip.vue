<script setup lang="ts">
/**
 * The chip at the end of the formula row for a formula the file stores no value for, or whose saved
 * value may be out of date, explained on hover (`useSheetComputedNote`). For the `chips` slot of
 * `SheetEditor`.
 */
import { HelpTip } from "../help-tip";
import type { ComputedNote } from "./useSheetComputedNote";

defineProps<{ note: ComputedNote }>();
</script>

<template>
  <span class="computed-chip" :class="{ failed: note.failed }" data-testid="canvas-amba-computed" :data-failed="note.failed ? '1' : '0'">
    <span class="computed-label" data-testid="canvas-amba-label">{{ note.label }}</span>
    <HelpTip :icon="note.failed ? 'mdi:alert-circle-outline' : 'mdi:calculator-variant-outline'" :label="note.label" :text="`${note.label}\n${note.tip}`" testid="canvas-amba-help" side="bottom" />
  </span>
</template>

<style scoped>
.computed-chip {
  position: relative;
  display: inline-flex;
}

.computed-chip.failed {
  color: var(--ao-color-warning);
}

/* Read by screen readers; the icon's tip shows it. */
.computed-label {
  position: absolute;
  width: 1px;
  height: 1px;
  margin: -1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
}
</style>
