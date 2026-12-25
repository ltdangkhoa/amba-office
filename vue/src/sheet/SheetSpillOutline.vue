<script setup lang="ts">
/** A thin outline of the spill the selected cell is in, for the `overlay-middle` slot of `SheetEditor`. */
import { boxStyle } from "./useSheetOverlayBoxes";
import type { SheetSpill } from "./useSheetSpill";

defineProps<{ spill: SheetSpill }>();
</script>

<template>
  <div
    v-for="(b, i) in spill.boxes.value"
    :key="i"
    class="spill-range"
    data-testid="canvas-spill-range"
    :data-range="`${spill.current.value!.firstRow},${spill.current.value!.firstCol},${spill.current.value!.lastRow},${spill.current.value!.lastCol}`"
    :style="boxStyle(b)"
  ></div>
</template>

<style scoped>
.spill-range {
  position: absolute;
  pointer-events: none;
  box-shadow: inset 0 0 0 1px var(--ao-sheet-spill, var(--ao-color-primary));
}
</style>
