<script setup lang="ts">
/**
 * The selection box of the selected shape: the shape's frame, turned by its
 * rotation, with 8 resize handles and a rotate handle. It only reports presses
 * (`begin`); `useSlideTransform` runs the drag and the preview.
 */
import { computed } from "vue";
import { useSlidePort } from "./port";
import type { SlideTextKey } from "./slideMessages";
import { RESIZE_HANDLES, type ResizeHandle, type XfrmFrame } from "./slideXfrm";
import type { TransformKind } from "./useSlideTransform";

const props = defineProps<{ frame: XfrmFrame; scale: number; dragging: TransformKind | null }>();
const emit = defineEmits<{ begin: [kind: TransformKind, handle: ResizeHandle | null, e: PointerEvent] }>();
const { t } = useSlidePort<SlideTextKey>();

const style = computed(() => ({
  left: `${props.frame.x * props.scale}px`,
  top: `${props.frame.y * props.scale}px`,
  width: `${Math.max(1, props.frame.w * props.scale)}px`,
  height: `${Math.max(1, props.frame.h * props.scale)}px`,
  transform: props.frame.rot ? `rotate(${props.frame.rot}deg)` : undefined,
}));

/** Direction of each handle on the unturned box, degrees clockwise from straight up. */
const DIRECTION: Record<ResizeHandle, number> = { n: 0, ne: 45, e: 90, se: 135, s: 180, sw: 225, w: 270, nw: 315 };
const CURSORS = ["ns-resize", "nesw-resize", "ew-resize", "nwse-resize"];

/** The resize cursor that matches the handle's direction once the box is turned. */
function cursorOf(h: ResizeHandle): string {
  const turned = (DIRECTION[h] + props.frame.rot + 360) % 180;
  return CURSORS[Math.round(turned / 45) % 4];
}
</script>

<template>
  <div class="slide-xfrm" :class="{ 'slide-xfrm--drag': dragging }" :style="style" data-testid="slide-xfrm-box" @pointerdown.stop="emit('begin', 'move', null, $event)">
    <button
      v-for="h in RESIZE_HANDLES"
      :key="h"
      type="button"
      tabindex="-1"
      class="slide-xfrm-handle"
      :class="`slide-xfrm-handle--${h}`"
      :style="{ cursor: cursorOf(h) }"
      :aria-label="t('slides_xfrm_resize')"
      :data-testid="`slide-xfrm-handle-${h}`"
      @pointerdown.stop="emit('begin', 'resize', h, $event)"
    />
    <span class="slide-xfrm-stem" />
    <button
      type="button"
      tabindex="-1"
      class="slide-xfrm-handle slide-xfrm-rotate"
      :aria-label="t('slides_xfrm_rotate')"
      data-testid="slide-xfrm-rotate"
      @pointerdown.stop="emit('begin', 'rotate', null, $event)"
    />
  </div>
</template>

<style scoped>
.slide-xfrm {
  position: absolute;
  box-sizing: border-box;
  border: 1px solid var(--ao-color-primary);
  cursor: move;
  touch-action: none;
  transform-origin: 50% 50%;
}

.slide-xfrm-handle {
  position: absolute;
  box-sizing: border-box;
  width: 9px;
  height: 9px;
  margin: -4.5px 0 0 -4.5px;
  padding: 0;
  border: 1.5px solid var(--ao-color-primary);
  border-radius: 2px;
  background: #fff;
  touch-action: none;
}

.slide-xfrm-handle--nw {
  left: 0;
  top: 0;
}

.slide-xfrm-handle--n {
  left: 50%;
  top: 0;
}

.slide-xfrm-handle--ne {
  left: 100%;
  top: 0;
}

.slide-xfrm-handle--e {
  left: 100%;
  top: 50%;
}

.slide-xfrm-handle--se {
  left: 100%;
  top: 100%;
}

.slide-xfrm-handle--s {
  left: 50%;
  top: 100%;
}

.slide-xfrm-handle--sw {
  left: 0;
  top: 100%;
}

.slide-xfrm-handle--w {
  left: 0;
  top: 50%;
}

.slide-xfrm-stem {
  position: absolute;
  left: 50%;
  top: -22px;
  width: 0;
  height: 22px;
  border-left: 1px solid var(--ao-color-primary);
  pointer-events: none;
}

.slide-xfrm-rotate {
  left: 50%;
  top: -22px;
  width: 11px;
  height: 11px;
  margin: -5.5px 0 0 -5.5px;
  border-radius: 50%;
  cursor: grab;
}

.slide-xfrm--drag .slide-xfrm-rotate {
  cursor: grabbing;
}
</style>
