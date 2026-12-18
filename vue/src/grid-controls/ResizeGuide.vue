<script setup lang="ts">
/**
 * The guide line and size tooltip of a column or row resize, in view pixels over the grid, as
 * Excel draws them while a header boundary is dragged. Draws nothing while `guide` is null.
 */
import { computed } from "vue";
import type { ResizeGuideState } from "./gridControls";

const props = defineProps<{ guide: ResizeGuideState | null }>();

const lineStyle = computed(() => {
  const g = props.guide;
  if (!g) return {};
  return g.axis === "col" ? { left: `${g.pos - 1}px`, top: "0", bottom: "0", width: "0" } : { top: `${g.pos - 1}px`, left: "0", right: "0", height: "0" };
});
const tipStyle = computed(() => {
  const g = props.guide;
  if (!g) return {};
  return g.axis === "col" ? { left: `${g.pos + 6}px`, top: "2px" } : { left: "2px", top: `${g.pos + 6}px` };
});
const LINE = {
  col: "col ao:[border-left:1px_dashed_var(--ao-color-foreground)]",
  row: "row ao:[border-top:1px_dashed_var(--ao-color-foreground)]",
};
</script>

<template>
  <template v-if="guide">
    <div :class="['resize-guide ao:absolute ao:pointer-events-none ao:z-3', LINE[guide.axis]]" :style="lineStyle" data-testid="canvas-resize-guide"></div>
    <div
      class="resize-tip ao:absolute ao:pointer-events-none ao:z-4 ao:text-[12px] ao:leading-[1.3] ao:py-[1px] ao:px-[6px] ao:whitespace-nowrap ao:rounded-[4px] ao:border ao:border-border ao:bg-card ao:text-foreground ao:[box-shadow:0_1px_3px_rgb(0_0_0/0.15)]"
      :style="tipStyle"
      data-testid="canvas-resize-tip"
    >{{ guide.label }}</div>
  </template>
</template>
