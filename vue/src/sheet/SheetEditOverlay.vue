<script setup lang="ts">
/**
 * The canvas grid's editing overlay, over the cells: the coloured boxes of the
 * references of a formula being edited, the cell editor's coloured text (a mirror under the
 * editor, whose own text is then transparent), and the fill handle with its drag outline and
 * the value tooltip.
 */
import { onBeforeUnmount, ref, watch, type CSSProperties } from "vue";
import type { GridBox as Box } from "amba-office-render";
import type { SheetTextKey } from "./sheetEditPorts";

const props = defineProps<{
  refBoxes: Array<Box & { color: string; key: string }>;
  /** The cell editor's box and look, and the draft cut into coloured runs (a formula). */
  mirror: { style: CSSProperties; runs: Array<{ text: string; color: string | null }> } | null;
  /** The cell editor, whose scroll the mirror follows. */
  editorEl: HTMLTextAreaElement | null;
  handle: Box | null;
  preview: Box[];
  tip: { left: number; top: number; text: string } | null;
  /** The host's texts. */
  text: (key: SheetTextKey) => string;
}>();
const emit = defineEmits<{ (e: "handleDown", ev: PointerEvent): void; (e: "handleDblClick", ev: MouseEvent): void }>();

const px = (b: Box) => ({ left: `${b.left}px`, top: `${b.top}px`, width: `${b.width}px`, height: `${b.height}px` });

const mirrorEl = ref<HTMLElement | null>(null);
function sync() {
  if (mirrorEl.value && props.editorEl) {
    mirrorEl.value.scrollTop = props.editorEl.scrollTop;
    mirrorEl.value.scrollLeft = props.editorEl.scrollLeft;
  }
}
watch(
  () => props.editorEl,
  (el, old) => {
    old?.removeEventListener("scroll", sync);
    el?.addEventListener("scroll", sync, { passive: true });
  },
  { immediate: true },
);
onBeforeUnmount(() => props.editorEl?.removeEventListener("scroll", sync));
</script>

<template>
  <div
    v-for="b in refBoxes"
    :key="b.key"
    class="edit-ov formula-ref"
    data-testid="canvas-formula-ref"
    :data-color="b.color"
    :style="{ ...px(b), borderColor: b.color, backgroundColor: `color-mix(in srgb, ${b.color} 10%, transparent)` }"
  ></div>
  <div
    v-if="mirror"
    ref="mirrorEl"
    class="edit-ov editor-mirror"
    data-testid="canvas-editor-mirror"
    aria-hidden="true"
    :style="mirror.style"
  ><span v-for="(r, i) in mirror.runs" :key="i" :style="r.color ? { color: r.color } : undefined">{{ r.text }}</span>{{ "​" }}</div>
  <div v-for="(b, i) in preview" :key="`fp${i}`" class="edit-ov fill-preview" data-testid="canvas-fill-preview" :style="px(b)"></div>
  <div v-if="tip" class="edit-ov fill-tip" data-testid="canvas-fill-tip" :style="{ left: `${tip.left}px`, top: `${tip.top}px` }">{{ tip.text }}</div>
  <div
    v-if="handle"
    class="edit-ov fill-handle"
    data-testid="canvas-fill-handle"
    :title="text('canvas_fill_handle_tip')"
    :style="px(handle)"
    @pointerdown="emit('handleDown', $event)"
    @mousedown.stop.prevent
    @dblclick="emit('handleDblClick', $event)"
  ></div>
</template>

<style scoped>
.edit-ov {
  position: absolute;
  pointer-events: none;
}

.formula-ref {
  border: 2px solid;
  box-sizing: border-box;
}

/* Under the cell editor (z-index 2), exactly in its box and font. */
.editor-mirror {
  box-sizing: border-box;
  margin: 0;
  padding: 1px 2px 0;
  overflow: hidden;
  z-index: 1;
}

.fill-preview {
  box-sizing: border-box;
  border: 1px dashed var(--ao-color-muted-foreground);
}

.fill-tip {
  z-index: 3;
  font-size: 12px;
  line-height: 1.4;
  padding: 1px 6px;
  border-radius: 4px;
  border: 1px solid var(--ao-color-border);
  background: var(--ao-color-card);
  color: var(--ao-color-foreground);
  white-space: pre;
  max-width: 240px;
  overflow: hidden;
  text-overflow: ellipsis;
}

.fill-handle {
  pointer-events: auto;
  cursor: crosshair;
  z-index: 2;
  background: var(--ao-color-primary);
  border: 1px solid var(--ao-color-card);
  box-sizing: content-box;
}
</style>
