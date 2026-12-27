<script setup lang="ts">
/**
 * One slide of the slide view: its display list painted on a canvas at the device
 * pixel ratio, with highlight boxes (find hits, the reference, the selection and an outlined
 * shape) laid over it as elements. A slide
 * without its list yet is a blank white box of the right size.
 */
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { cssFont, type DisplayList, type FontRecord, paintDisplayList, releaseCanvas } from "amba-office-render";
import { documentFonts } from "../document/fonts";
import { pictures } from "./pictures";
import type { SlidePtRect } from "./types";

export interface SlideMark {
  rect: SlidePtRect;
  /** `caret` and `edit` (the paragraph being typed in) are typing on the slide. Its look: the class
   * `slide-mark--<kind>`, which a host gives for a kind of its own. */
  kind: "find" | "current" | "ref" | "sel" | "shape" | "caret" | "edit" | (string & {});
  /** Text a host's mark shows over the place (`phase`: old, then new). It is drawn only, never written. */
  text?: string;
  phase?: "old" | "new";
}

const props = defineProps<{
  slide: number;
  list: DisplayList | null;
  widthPt: number;
  heightPt: number;
  /** CSS px per point. */
  scale: number;
  dpr: number;
  marks?: SlideMark[];
  /** Outline the whole slide (a slide reference, or the current thumbnail). */
  outlined?: boolean;
  /** The host's classes on the place it asked for (`SlidePort.placeClass`). */
  placeClass?: { mark?: string; page?: string };
  thumb?: boolean;
}>();

const canvasRef = ref<HTMLCanvasElement | null>(null);
const cssW = computed(() => Math.max(1, Math.round(props.widthPt * props.scale)));
const cssH = computed(() => Math.max(1, Math.round(props.heightPt * props.scale)));

function resolveFont(font: FontRecord, size: number): string {
  return `${cssFont(font, size)}, "Noto Sans", sans-serif`;
}

let frame = 0;
let queued = false;
function paint() {
  frame = 0;
  queued = false;
  const canvas = canvasRef.value;
  if (!canvas) return;
  const w = Math.max(1, Math.round(cssW.value * props.dpr));
  const h = Math.max(1, Math.round(cssH.value * props.dpr));
  if (canvas.width !== w) canvas.width = w;
  if (canvas.height !== h) canvas.height = h;
  let ctx: CanvasRenderingContext2D | null = null;
  try {
    ctx = canvas.getContext("2d");
  } catch {
    ctx = null;
  }
  if (!ctx) return;
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, w, h);
  const list = props.list;
  if (!list) return;
  for (const f of list.fonts) documentFonts.request(resolveFont(f, 12));
  paintDisplayList(ctx, list, { scale: props.scale, dpr: props.dpr, resolveFont });
}

function schedule() {
  if (queued) return;
  if (typeof requestAnimationFrame === "undefined") return paint();
  queued = true;
  const id = requestAnimationFrame(paint);
  if (queued) frame = id;
}

watch(
  () => [props.list, props.scale, props.dpr, props.widthPt, props.heightPt] as const,
  () => schedule(),
);
watch(
  () => props.list,
  (list, before) => {
    showList(list);
    if (before) pictures.hide(before);
  },
);
function showList(list: DisplayList | null) {
  if (list?.images.length) void pictures.show(list).then(() => props.list === list && schedule());
}

let offFonts: (() => void) | null = null;
onMounted(() => {
  schedule();
  showList(props.list);
  offFonts = documentFonts.onLoaded(schedule);
});
onBeforeUnmount(() => {
  offFonts?.();
  if (frame && typeof cancelAnimationFrame !== "undefined") cancelAnimationFrame(frame);
  // Its pixels go now, not when the detached element is collected.
  releaseCanvas(canvasRef.value);
  if (props.list) pictures.hide(props.list);
});

const markStyle = (r: SlidePtRect) => ({
  left: `${r.x * props.scale}px`,
  top: `${r.y * props.scale}px`,
  width: `${Math.max(1, r.w * props.scale)}px`,
  height: `${Math.max(1, r.h * props.scale)}px`,
});
</script>

<template>
  <div
    class="slide-canvas"
    :class="[{ 'slide-canvas--thumb': thumb, 'slide-canvas--asked': outlined && !thumb, 'slide-canvas--current': outlined && thumb }, outlined && !thumb ? placeClass?.page : '']"
    :style="{ width: `${cssW}px`, height: `${cssH}px` }"
    :data-slide="slide"
    :data-painted="list ? 'true' : 'false'"
  >
    <canvas ref="canvasRef" class="slide-canvas-el" :style="{ width: `${cssW}px`, height: `${cssH}px` }" />
    <template v-if="!thumb">
      <div
        v-for="(m, i) in marks ?? []"
        :key="i"
        class="slide-mark"
        :class="[`slide-mark--${m.kind}`, m.kind === 'ref' || m.kind === 'shape' ? placeClass?.mark : '']"
        :data-mark="m.kind"
        :data-phase="m.phase"
        :style="markStyle(m.rect)"
      >{{ m.text }}</div>
      <slot />
    </template>
  </div>
</template>

<style scoped>
.slide-canvas {
  position: relative;
  flex: none;
  user-select: none;
  background: #fff;
  box-shadow: 0 1px 3px rgba(0, 0, 0, 0.18), 0 4px 14px rgba(0, 0, 0, 0.1);
}

.slide-canvas.slide-canvas--asked {
  outline: 2px solid var(--ao-color-primary);
  outline-offset: 2px;
}

.slide-canvas--thumb {
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.2);
}

.slide-canvas--current {
  outline: 2px solid var(--ao-color-primary);
  outline-offset: 1px;
}

.slide-canvas-el {
  display: block;
}

.slide-mark {
  position: absolute;
  pointer-events: none;
  border-radius: 1px;
  mix-blend-mode: multiply;
}

.slide-mark--find {
  background: rgba(255, 213, 0, 0.45);
}

.slide-mark--current {
  background: rgba(255, 140, 0, 0.6);
  outline: 1px solid rgba(200, 90, 0, 0.9);
}

.slide-mark--ref {
  background: rgba(255, 213, 0, 0.5);
  outline: 1px solid rgba(214, 160, 0, 0.9);
}

.slide-mark--sel {
  background: rgba(50, 120, 255, 0.3);
}

.slide-mark--shape {
  mix-blend-mode: normal;
  outline: 2px solid var(--ao-color-primary);
  outline-offset: 2px;
}

.slide-mark--edit {
  mix-blend-mode: normal;
  outline: 1px dashed var(--ao-color-primary);
  outline-offset: 2px;
}

.slide-mark--caret {
  mix-blend-mode: normal;
  min-width: 1.5px;
  background: var(--ao-color-primary);
  animation: slide-caret-blink 1s steps(1) infinite;
}

@keyframes slide-caret-blink {
  50% {
    opacity: 0;
  }
}

@media (prefers-reduced-motion: reduce) {
  .slide-mark--caret {
    animation: none;
  }
}
</style>
