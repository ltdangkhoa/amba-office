<script setup lang="ts">
/**
 * One printed page of the PDF dialog's preview: its display list painted on a canvas at the device
 * pixel ratio. A page without its list yet is a blank white box of the right size.
 */
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { cssFont, loadDisplayListImages, paintDisplayList, releaseCanvas, releaseDisplayListImages, type DisplayList, type FontRecord } from "amba-office-render";
import { documentFonts } from "../document/fonts";

const props = defineProps<{
  /** From 0. */
  page: number;
  list: DisplayList | null;
  widthPt: number;
  heightPt: number;
  /** CSS px per point. */
  scale: number;
  dpr: number;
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

function loadImages(list: DisplayList | null) {
  if (list?.images.length) void loadDisplayListImages(list).then(() => props.list === list && schedule());
}

watch(
  () => [props.list, props.scale, props.dpr, props.widthPt, props.heightPt] as const,
  ([list], [before]) => {
    schedule();
    loadImages(list);
    // A page is read again each time it is shown.
    if (before && before !== list) releaseDisplayListImages([before]);
  },
);

let offFonts: (() => void) | null = null;
onMounted(() => {
  schedule();
  loadImages(props.list);
  offFonts = documentFonts.onLoaded(schedule);
});
onBeforeUnmount(() => {
  offFonts?.();
  if (frame && typeof cancelAnimationFrame !== "undefined") cancelAnimationFrame(frame);
  // Its pixels go now, not when the detached element is collected.
  releaseCanvas(canvasRef.value);
  if (props.list) releaseDisplayListImages([props.list]);
});
</script>

<template>
  <div class="sheet-pdf-page" :style="{ width: `${cssW}px`, height: `${cssH}px` }" :data-slide="page" :data-painted="list ? 'true' : 'false'">
    <canvas ref="canvasRef" :style="{ width: `${cssW}px`, height: `${cssH}px` }" />
  </div>
</template>

<style scoped>
.sheet-pdf-page {
  position: relative;
  flex: none;
  user-select: none;
  background: #fff;
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.2);
}

.sheet-pdf-page canvas {
  display: block;
}
</style>
