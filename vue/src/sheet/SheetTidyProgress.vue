<script setup lang="ts">
/**
 * Cleaning the file is running (`useSheetTidy`): a spinner, the host's phases as steps, the elapsed
 * seconds. Draw it in a `dialogs` slot of `SheetEditor` while `tidy.running` is true.
 */
import { computed } from "vue";
import { TIDY_PHASES, type TidyPhase } from "amba-office-render";
import { Icon } from "../icon";
import type { SheetTextKey, SheetTextParams } from "./sheetEditPorts";

const props = defineProps<{
  phase: TidyPhase | null;
  elapsed: number;
  /** The host's texts. */
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
}>();
const current = computed(() => (props.phase ? TIDY_PHASES.indexOf(props.phase) : 0));
</script>

<template>
  <div class="canvas-tidy-progress" role="status" aria-live="polite" data-testid="canvas-tidy-progress" :data-phase="phase ?? undefined">
    <Icon icon="mdi:loading" width="16" class="canvas-tidy-spin" />
    <span class="canvas-tidy-running">{{ text("canvas_tidy_running") }}</span>
    <ol class="canvas-tidy-steps">
      <li v-for="(p, i) in TIDY_PHASES" :key="p" :class="{ done: i < current, now: i === current }" :data-testid="`canvas-tidy-step-${p}`">
        <Icon v-if="i < current" icon="mdi:check" width="12" />{{ text(`canvas_tidy_phase_${p}`) }}
      </li>
    </ol>
    <span class="canvas-tidy-elapsed" data-testid="canvas-tidy-elapsed">{{ text("canvas_tidy_elapsed", { s: elapsed }) }}</span>
  </div>
</template>

<style scoped>
.canvas-tidy-progress {
  position: absolute;
  top: 40px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 20;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  box-sizing: border-box;
  max-width: calc(100% - 32px);
  padding: 8px 12px;
  font-size: 12px;
  background: var(--ao-color-card);
  color: var(--ao-color-foreground);
  border: 1px solid var(--ao-color-border);
  border-radius: 6px;
  box-shadow: 0 6px 20px rgb(0 0 0 / 18%);
}

.canvas-tidy-running {
  font-weight: 500;
}

.canvas-tidy-spin {
  animation: ao-tidy-spin 0.9s linear infinite;
  color: var(--ao-color-primary);
}

@keyframes ao-tidy-spin {
  to {
    transform: rotate(360deg);
  }
}

.canvas-tidy-steps {
  display: flex;
  gap: 8px;
  margin: 0;
  padding: 0;
  list-style: none;
  color: var(--ao-color-muted-foreground);
}

.canvas-tidy-steps li {
  display: inline-flex;
  align-items: center;
  gap: 2px;
}

.canvas-tidy-steps .done {
  color: var(--ao-color-foreground);
}

.canvas-tidy-steps .now {
  color: var(--ao-color-primary);
  font-weight: 600;
}

.canvas-tidy-elapsed {
  font-variant-numeric: tabular-nums;
  color: var(--ao-color-muted-foreground);
}
</style>
