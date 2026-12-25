<script setup lang="ts">
/**
 * The line under the grid for a typed text the file did not take: where it belongs, what the cell
 * holds now when another writer changed it, and the ways out. Pressing it never takes the focus
 * from the cell.
 */
import { Icon } from "../icon";
import type { SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import type { SheetKept } from "./useSheetKept";

const props = defineProps<{
  kept: SheetKept;
  /** The host's texts. */
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
}>();
const { shown } = props.kept;

function line(): string {
  const k = shown.value!;
  // It may be another cell by now: Enter does not write there before the user has gone to it.
  if (k.lost) return k.asked ? props.text("canvas_kept_place", { at: k.at, text: k.theirs ?? "" }) : props.text("canvas_kept_lost", { at: k.at, text: k.value });
  if (!k.open) return props.text("canvas_kept_waiting", { at: k.at, text: k.value });
  if (k.theirs === null && k.moved) return props.text("canvas_kept_moved", { at: k.at });
  if (k.theirs === null) return props.text("canvas_kept_open", { at: k.at });
  return k.theirs === "" ? props.text("canvas_kept_emptied", { at: k.at }) : props.text("canvas_kept_changed", { at: k.at, text: k.theirs });
}
</script>

<template>
  <div v-if="shown" class="canvas-kept" role="status" data-testid="canvas-kept" :data-open="shown.open" @mousedown.prevent>
    <Icon icon="mdi:alert-circle-outline" width="16" class="canvas-kept-icon" />
    <span class="canvas-kept-text" :title="line()" data-testid="canvas-kept-text">{{ line() }}</span>
    <span v-if="shown.more" class="canvas-kept-more" data-testid="canvas-kept-more">{{ `+${shown.more}` }}</span>
    <button v-if="!shown.open && shown.reachable" type="button" class="canvas-kept-action" data-testid="canvas-kept-back" @click="kept.back()">{{ text("canvas_kept_back") }}</button>
    <button type="button" class="canvas-kept-action" data-testid="canvas-kept-copy" @click="kept.copy()">{{ text("canvas_kept_copy") }}</button>
    <button type="button" class="canvas-kept-action" data-testid="canvas-kept-discard" @click="kept.discard()">{{ text("canvas_kept_discard") }}</button>
  </div>
</template>

<style scoped>
/* In the flow under the grid: over it, it could cover the cell the text is in. */
.canvas-kept {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  gap: 6px;
  min-width: 0;
  padding: 4px 8px;
  font-size: 12px;
  border-top: 1px solid var(--ao-color-border);
  background: var(--ao-color-card);
  color: var(--ao-color-foreground);
}

.canvas-kept-icon {
  flex-shrink: 0;
  color: var(--ao-color-warning);
}

.canvas-kept-text {
  flex: 1 1 0;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.canvas-kept-more {
  flex-shrink: 0;
  color: var(--ao-color-muted-foreground);
}

.canvas-kept-action {
  flex-shrink: 0;
  padding: 2px 8px;
  font-family: inherit;
  font-size: 12px;
  white-space: nowrap;
  cursor: pointer;
  color: inherit;
  background: transparent;
  border: 1px solid var(--ao-color-border);
  border-radius: 4px;
}

.canvas-kept-action:hover {
  background: var(--ao-color-muted);
}
</style>
