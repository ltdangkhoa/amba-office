<script setup lang="ts">
/**
 * The faint prompts in the slide's empty placeholders ("Click to add title").
 * Drawn over the canvas only: they are not in the display list, so neither the thumbnails nor
 * the PDF export has them, and they never reach the file. They take no pointer events; the click
 * on the slide is `useSlidePlaceholders.onClick`.
 */
import type { useSlidePlaceholders } from "./useSlidePlaceholders";

const props = defineProps<{ places: ReturnType<typeof useSlidePlaceholders>; scale: number }>();

const px = (pt: number) => `${pt * props.scale}px`;
const FONT_MAX = 28;
const FONT_MIN = 12;
</script>

<template>
  <div class="slide-ph" data-testid="slide-ph-layer">
    <template v-for="ph in places.list.value" :key="`${ph.shape ?? 'new'}:${ph.idx}:${ph.phType}`">
      <div
        v-if="!places.isTyping(ph)"
        class="slide-ph-box"
        :style="{ left: px(ph.rect.x), top: px(ph.rect.y), width: px(ph.rect.w), height: px(ph.rect.h), fontSize: `${Math.max(FONT_MIN, Math.min(ph.size ?? 18, FONT_MAX) * scale)}px` }"
        data-testid="slide-ph-prompt"
        :data-ph-role="ph.role"
        :data-ph-shape="ph.shape ?? ''"
        :data-ph-idx="ph.idx"
        >{{ places.prompt(ph) }}</div
      >
    </template>
  </div>
</template>

<style scoped>
.slide-ph {
  position: absolute;
  inset: 0;
  pointer-events: none;
}

.slide-ph-box {
  position: absolute;
  box-sizing: border-box;
  padding: 7px 10px;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  color: rgba(110, 110, 110, 0.55);
  font-family: "Noto Sans", sans-serif;
  line-height: 1.2;
  border: 1px dashed rgba(128, 128, 128, 0.4);
  user-select: none;
}
</style>
