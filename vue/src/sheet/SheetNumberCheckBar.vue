<script setup lang="ts">
/**
 * The number check's bar over the grid: how many cells differ from a recalculation, previous / next
 * difference, accept this cell or all, close. The cells the check could not compute are counted in
 * the [?] tip. Draw it in a `dialogs` slot of `SheetEditor` while `check.open` is true.
 */
import { HelpTip } from "../help-tip";
import { Icon } from "../icon";
import type { SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import type { SheetNumberCheck } from "./useSheetNumberCheck";

const props = defineProps<{
  check: SheetNumberCheck;
  editable: boolean;
  /** The host's texts. */
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
}>();
const emit = defineEmits<{ (e: "done"): void }>();

const close = () => (props.check.close(), emit("done"));
</script>

<template>
  <div class="canvas-numcheck" role="status" data-testid="canvas-numcheck" :data-count="check.count.value">
    <Icon :icon="check.running.value ? 'mdi:loading' : 'mdi:calculator-variant-outline'" width="16" class="canvas-numcheck-icon" :class="{ spin: check.running.value }" />
    <span class="canvas-numcheck-text" data-testid="canvas-numcheck-text">
      <template v-if="check.running.value && !check.result.value">{{ text("canvas_numcheck_running") }}</template>
      <template v-else-if="check.result.value?.skipped">{{ text("canvas_numcheck_skipped") }}</template>
      <template v-else-if="check.count.value">{{ text("canvas_numcheck_count", { n: check.count.value }) }}</template>
      <template v-else>{{ text("canvas_numcheck_none") }}</template>
    </span>
    <HelpTip
      :text="check.unchecked.value ? `${text('canvas_numcheck_tip_rule')}\n${text('canvas_numcheck_unchecked', { n: check.unchecked.value })}` : text('canvas_numcheck_tip_rule')"
      :icon="check.unchecked.value ? 'mdi:alert-circle-outline' : 'mdi:help-circle-outline'"
      testid="canvas-numcheck-help"
      side="bottom"
    />
    <span v-if="check.unchecked.value" class="ao:sr-only" data-testid="canvas-numcheck-unchecked">{{ check.unchecked.value }}</span>
    <template v-if="check.count.value">
      <span class="canvas-numcheck-index" data-testid="canvas-numcheck-index">{{ check.index.value > 0 ? `${check.index.value}/${check.count.value}` : "" }}</span>
      <button type="button" class="canvas-numcheck-btn" :title="text('canvas_numcheck_prev')" :aria-label="text('canvas_numcheck_prev')" data-testid="canvas-numcheck-prev" @click="check.prev()">
        <Icon icon="mdi:chevron-up" width="16" />
      </button>
      <button type="button" class="canvas-numcheck-btn" :title="text('canvas_numcheck_next')" :aria-label="text('canvas_numcheck_next')" data-testid="canvas-numcheck-next" @click="check.next()">
        <Icon icon="mdi:chevron-down" width="16" />
      </button>
      <template v-if="editable">
        <button type="button" class="canvas-numcheck-action" :disabled="check.disabled.value || check.index.value < 1" data-testid="canvas-numcheck-accept" @click="check.accept('current')">
          {{ text("canvas_numcheck_accept") }}
        </button>
        <button type="button" class="canvas-numcheck-action" :disabled="check.disabled.value" data-testid="canvas-numcheck-accept-all" @click="check.accept('all')">
          {{ text("canvas_numcheck_accept_all") }}
        </button>
      </template>
    </template>
    <button type="button" class="canvas-numcheck-btn" :title="text('canvas_numcheck_close')" :aria-label="text('canvas_numcheck_close')" data-testid="canvas-numcheck-close" @click="close">
      <Icon icon="mdi:close" width="16" />
    </button>
  </div>
</template>

<style scoped>
.canvas-numcheck {
  position: absolute;
  top: 6px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 19;
  display: flex;
  align-items: center;
  gap: 6px;
  box-sizing: border-box;
  max-width: calc(100% - 36px);
  padding: 4px 8px;
  font-size: 12px;
  background: var(--ao-color-card);
  color: var(--ao-color-foreground);
  border: 1px solid var(--ao-color-border);
  border-radius: 8px;
  box-shadow: 0 6px 20px rgb(0 0 0 / 18%);
}

.canvas-numcheck-icon {
  flex-shrink: 0;
}

.canvas-numcheck-text {
  white-space: nowrap;
  font-weight: 500;
}

.canvas-numcheck-index {
  min-width: 28px;
  color: var(--ao-color-muted-foreground);
  white-space: nowrap;
}

.canvas-numcheck-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  width: 24px;
  height: 24px;
  padding: 0;
  cursor: pointer;
  background: transparent;
  border: 0;
  border-radius: 4px;
  color: var(--ao-color-muted-foreground);
}

.canvas-numcheck-btn:hover {
  background: var(--ao-color-muted);
  color: var(--ao-color-foreground);
}

.canvas-numcheck-action {
  flex-shrink: 0;
  padding: 2px 8px;
  font-family: inherit;
  font-size: 12px;
  white-space: nowrap;
  cursor: pointer;
  background: transparent;
  border-radius: 4px;
  border: 1px solid var(--ao-color-border);
  color: var(--ao-color-foreground);
}

.canvas-numcheck-action:hover:not(:disabled) {
  background: var(--ao-color-muted);
}

.canvas-numcheck-action:disabled {
  cursor: default;
  opacity: 0.5;
}

.spin {
  animation: ao-numcheck-spin 1s linear infinite;
}

@keyframes ao-numcheck-spin {
  to {
    transform: rotate(360deg);
  }
}
</style>
