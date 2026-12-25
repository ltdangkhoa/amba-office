<script setup lang="ts">
/**
 * What typing on a slide adds to the slide's element (`useSlideTyping`): the hidden
 * textarea at the caret (keys, IME, paste) and, while the file has not caught up with the typed
 * text, an overlay of that text at the paragraph. The caret and the selection themselves are
 * marks of `SlideCanvas`.
 */
import { computed } from "vue";
import { useSlidePort } from "./port";
import type { SlideTextKey } from "./slideMessages";
import type { useSlideTyping } from "./useSlideTyping";

const props = defineProps<{ typing: ReturnType<typeof useSlideTyping>; scale: number }>();
const { t } = useSlidePort<SlideTextKey>();

const px = (pt: number) => `${pt * props.scale}px`;
const session = computed(() => props.typing.session.value);

const inputStyle = computed(() => {
  const r = props.typing.inputPos.value;
  const s = session.value;
  if (!r || !s) return {};
  return { left: px(r.x), top: px(r.y), width: px(Math.max(40, s.box.w)), height: px(r.h) };
});

const overlayStyle = computed(() => {
  const o = props.typing.overlay.value;
  if (!o) return {};
  return {
    left: px(o.box.x),
    top: px(o.box.y),
    minWidth: px(o.box.w),
    minHeight: px(o.lineH),
    fontSize: px(o.lineH / 1.2),
    lineHeight: px(o.lineH),
  };
});

/** U+000B reads as a line break in the overlay. */
const show = (s: string) => s.replace(/\u000b/g, "\n");
</script>

<template>
  <div v-if="session" class="slide-typing" data-testid="slide-typing">
    <div v-if="typing.overlay.value" class="slide-typing-overlay" :style="overlayStyle" data-testid="slide-typing-overlay"
      ><span>{{ show(typing.overlay.value.before) }}</span
      ><mark v-if="typing.overlay.value.selected">{{ show(typing.overlay.value.selected) }}</mark
      ><i v-else class="slide-typing-caret" /><span>{{ show(typing.overlay.value.after) }}</span></div
    >
    <textarea
      :ref="(el) => typing.setInput(el)"
      class="slide-typing-input"
      :style="inputStyle"
      wrap="off"
      rows="1"
      spellcheck="false"
      autocomplete="off"
      autocapitalize="off"
      :aria-label="t('slides_text_edit_label')"
      data-testid="slide-typing-input"
      @input="typing.onInput"
      @keydown="typing.onKeydown"
      @keyup="typing.syncSelection"
      @select="typing.syncSelection"
      @compositionstart="typing.onCompositionStart"
      @compositionend="typing.onCompositionEnd"
      @blur="typing.onBlur"
    />
  </div>
</template>

<style scoped>
.slide-typing {
  position: absolute;
  inset: 0;
  pointer-events: none;
}

.slide-typing-input {
  position: absolute;
  margin: 0;
  padding: 0;
  border: 0;
  outline: 0;
  resize: none;
  overflow: hidden;
  white-space: pre;
  opacity: 0;
  font-size: 16px;
  background: transparent;
  pointer-events: none;
}

.slide-typing-overlay {
  position: absolute;
  box-sizing: border-box;
  white-space: pre-wrap;
  background: #fff;
  color: rgb(26, 26, 26);
  font-family: "Noto Sans", sans-serif;
  outline: 1px dashed var(--ao-color-primary);
  outline-offset: 1px;
}

.slide-typing-overlay mark {
  background: rgba(50, 120, 255, 0.3);
  color: inherit;
}

.slide-typing-caret {
  display: inline-block;
  width: 0;
  height: 1em;
  vertical-align: text-bottom;
  border-left: 1.5px solid var(--ao-color-primary);
  animation: slide-caret-blink 1s steps(1) infinite;
}

@keyframes slide-caret-blink {
  50% {
    opacity: 0;
  }
}

@media (prefers-reduced-motion: reduce) {
  .slide-typing-caret {
    animation: none;
  }
}
</style>
