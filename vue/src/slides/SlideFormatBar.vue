<script setup lang="ts">
/**
 * The floating format bar of a slide being typed in (`useSlideFormat`): the shared
 * office format bar drawn small above the shape. Its buttons keep the focus in the typing
 * textarea; the size and font boxes take it and give it back (`useSlideTyping.onBlur`).
 */
import { useSlidePort } from "./port";
import type { SlideTextKey } from "./slideMessages";
import { OfficeFormatBar } from "../format-bar";
import type { useSlideFormat } from "./useSlideFormat";

const props = defineProps<{ format: ReturnType<typeof useSlideFormat> }>();
const { t } = useSlidePort<SlideTextKey>();

/** A press on the bar's own padding must not take the focus from the text (its inputs may). */
function onDown(e: MouseEvent) {
  if (!(e.target instanceof HTMLInputElement)) e.preventDefault();
}

function setRoot(el: unknown) {
  props.format.barEl.value = el instanceof HTMLElement ? el : null;
}
</script>

<template>
  <div v-if="format.visible.value" :ref="setRoot" class="slide-format-bar" :style="format.style.value" data-testid="slide-format-bar" @mousedown="onDown">
    <OfficeFormatBar
      :controls="format.controls.value"
      :label="t('slides_fmt_label')"
      :help="t('slides_fmt_help')"
      :narrow-at="0"
      @run="format.run"
      @done="() => {}"
    />
  </div>
</template>

<style scoped>
.slide-format-bar {
  z-index: 20;
  width: max-content;
  max-width: calc(100vw - 8px);
  border: 1px solid var(--ao-color-border);
  border-radius: 8px;
  background: var(--ao-color-card);
  box-shadow: 0 4px 16px rgba(0, 0, 0, 0.18);
}

/* A window narrower than the bar gets a second row: nothing is cut off. */
.slide-format-bar :deep(.fb-items) {
  flex-wrap: wrap;
}

.slide-format-bar :deep(.office-format-bar) {
  border-bottom: 0;
  border-radius: 8px;
  padding: 2px 4px;
}
</style>
