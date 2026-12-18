<script setup lang="ts">
/**
 * A grid's zoom control: the percentage with its presets, as Google Sheets has it. It only emits
 * `set`; the host owns the zoom (and its keys and pinch).
 */
import { useOfficeI18n } from "../i18n";

defineProps<{
  pct: number;
  options: number[];
  /** 28 px tall instead of 24, e.g. for a preview header. */
  tall?: boolean;
}>();
const emit = defineEmits<{ (e: "set", pct: number): void }>();
const { t } = useOfficeI18n();

const SELECT =
  "canvas-zoom-select ao:min-w-[62px] ao:py-0 ao:px-[4px] ao:text-[12px] ao:text-foreground ao:bg-muted ao:border ao:border-border ao:rounded-[4px] ao:cursor-pointer ao:outline-none ao:focus-visible:border-primary";
</script>

<template>
  <div class="canvas-zoom-control ao:inline-flex ao:items-center ao:shrink-0 ao:select-none" data-testid="canvas-zoom-control" @pointerdown.stop @wheel.prevent.stop>
    <select
      :class="[SELECT, tall ? 'tall ao:h-[28px]' : 'ao:h-[24px]']"
      :value="pct"
      :title="t('zoom_label')"
      :aria-label="t('zoom_label')"
      data-testid="canvas-zoom"
      @change="emit('set', Number(($event.target as HTMLSelectElement).value))"
    >
      <option v-for="z in options" :key="z" :value="z">{{ z }}%</option>
    </select>
  </div>
</template>
