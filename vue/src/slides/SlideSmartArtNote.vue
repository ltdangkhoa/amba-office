<script setup lang="ts">
/**
 * The small note under a selected SmartArt: the diagram is drawn from the picture of
 * itself PowerPoint stores, so its text cannot be edited here. A tip-style line, not a modal;
 * it goes away with the selection.
 */
import { computed } from "vue";
import { Icon } from "../icon";
import { useSlidePort } from "./port";
import type { SlideTextKey } from "./slideMessages";
import type { SlideShapeInfo } from "./types";

const props = defineProps<{ shape: SlideShapeInfo | null; scale: number }>();
const { t } = useSlidePort<SlideTextKey>();

const style = computed(() => {
  const r = props.shape?.rect;
  return r ? { left: `${r.x * props.scale}px`, top: `${(r.y + r.h) * props.scale + 6}px` } : {};
});
</script>

<template>
  <div v-if="shape?.element === 'smartart'" class="slide-smartart-note" :style="style" role="status" data-testid="slides-smartart-note">
    <Icon icon="mdi:information-outline" class="slide-smartart-note-icon" />
    <span>{{ t("slides_smartart_note") }}</span>
  </div>
</template>

<style scoped>
.slide-smartart-note {
  position: absolute;
  z-index: 15;
  display: flex;
  align-items: center;
  gap: 4px;
  max-width: 320px;
  padding: 3px 8px;
  border: 1px solid var(--ao-color-border);
  border-radius: 6px;
  background: var(--ao-color-card);
  color: var(--ao-color-muted-foreground);
  font-size: 12px;
  line-height: 1.35;
  box-shadow: 0 2px 8px rgba(0, 0, 0, 0.12);
  pointer-events: none;
}

.slide-smartart-note-icon {
  flex: none;
  width: 13px;
  height: 13px;
}
</style>
