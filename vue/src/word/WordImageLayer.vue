<script setup lang="ts">
/**
 * The selected picture of a Word page: a frame over it with a handle at each
 * corner. A press on a handle starts the resize (`useWordImage.startResize`); while it is
 * dragged the frame shows the size the release will write. Nothing here edits the file.
 */
import { computed } from "vue";
import type { Rect } from "amba-office-render";
import type { Corner } from "./wordImages";

const props = defineProps<{
  /** The picture's box, page points. */
  rect: Rect;
  /** The frame while a corner is dragged, page points. */
  preview?: Rect | null;
  /** CSS px per point. */
  scale: number;
  editable: boolean;
}>();
const emit = defineEmits<{ (e: "handle", ev: PointerEvent, corner: Corner): void }>();

const CORNERS: Corner[] = ["nw", "ne", "sw", "se"];
const box = computed(() => props.preview ?? props.rect);
const style = computed(() => ({
  left: `${box.value.x * props.scale}px`,
  top: `${box.value.y * props.scale}px`,
  width: `${box.value.w * props.scale}px`,
  height: `${box.value.h * props.scale}px`,
}));
</script>

<template>
  <div class="wpv-image-frame" :style="style" data-testid="word-image-frame" :data-dragging="preview ? 'true' : undefined" @pointerdown.stop>
    <template v-if="editable">
      <span
        v-for="c in CORNERS"
        :key="c"
        class="wpv-image-handle"
        :class="`wpv-image-handle--${c}`"
        :data-testid="`word-image-handle-${c}`"
        @pointerdown="emit('handle', $event, c)"
      />
    </template>
  </div>
</template>

<style scoped>
.wpv-image-frame {
  position: absolute;
  box-sizing: border-box;
  border: 2px solid var(--ao-color-primary);
  cursor: default;
  z-index: 2;
}

.wpv-image-frame[data-dragging=true] {
  background: rgba(50, 120, 255, 0.12);
}

.wpv-image-handle {
  position: absolute;
  width: 10px;
  height: 10px;
  box-sizing: border-box;
  background: var(--ao-color-card);
  border: 2px solid var(--ao-color-primary);
  border-radius: 2px;
}

.wpv-image-handle--nw {
  left: -6px;
  top: -6px;
  cursor: nwse-resize;
}

.wpv-image-handle--ne {
  right: -6px;
  top: -6px;
  cursor: nesw-resize;
}

.wpv-image-handle--sw {
  left: -6px;
  bottom: -6px;
  cursor: nesw-resize;
}

.wpv-image-handle--se {
  right: -6px;
  bottom: -6px;
  cursor: nwse-resize;
}
</style>
