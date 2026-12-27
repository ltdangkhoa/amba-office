<script lang="ts">
let clipSeq = 0;
</script>

<script setup lang="ts">
/**
 * One Word page of the page view: its display list painted on a canvas at the
 * device pixel ratio, with highlight boxes (find hits, the reference, the selection) laid over
 * it as elements, and the blinking text caret. A page without its list yet is a
 * blank sheet of the right size. With `part` only that strip of the page has pixels.
 */
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { kernedFont, cssFont, type DisplayList, type FontRecord, paintDisplayList, releaseCanvas } from "amba-office-render";
import { pictures } from "./pictures";
import { runKerning } from "./pageMeasure";
import { pagePixels, type PagePart } from "./pageParts";
import { wordFonts } from "./port";
import type { DocxPtRect } from "./types";
import type { PageMark } from "./pageText";
import type { TypedPatch } from "./typedDraw";

const props = defineProps<{
  page: number;
  list: DisplayList | null;
  widthPt: number;
  heightPt: number;
  /** CSS px per point. */
  scale: number;
  dpr: number;
  /** The part to draw; without it the whole page. */
  part?: PagePart;
  marks: PageMark[];
  /** Outline the whole page (a page reference). */
  outlined?: boolean;
  /** The host's classes on the place it asked for (`WordPort.placeClass`). */
  placeClass?: { mark?: string; page?: string };
  /** Small, no overlays (the thumbnails strip). */
  thumb?: boolean;
  /** The text caret's bar on this page, page points. */
  caret?: { x: number; y: number; h: number } | null;
  /** Changes on every caret move, restarting the blink. */
  caretKey?: number;
  /** Text typed in a paragraph, drawn over it until the page is laid out again. */
  patch?: TypedPatch | null;
}>();

const canvasRef = ref<HTMLCanvasElement | null>(null);
/** The typed text's clip in a table cell; ids are document-wide. */
const clipId = `word-patch-clip-${++clipSeq}`;
const cssW = computed(() => Math.round(props.widthPt * props.scale));
const cssH = computed(() => Math.round(props.heightPt * props.scale));

/** Points drawn beyond a strip's edges, for letters larger than their run says. */
const SPARE = 12;

/** The bundled family first, then Noto Sans (the engine's fallback) and the system's. */
function resolveFont(font: FontRecord, size: number): string {
  return `${cssFont(font, size)}, "Noto Sans", sans-serif`;
}

/** The strip the canvas shows, when that is not the whole page. */
const strip = shallowRef<(PagePart & { scale: number; dpr: number }) | null>(null);
const canvasStyle = computed(() => {
  const s = strip.value;
  if (!s) return { width: `${cssW.value}px`, height: `${cssH.value}px` };
  const px = (n: number) => `${((n / s.dpr) * props.scale) / s.scale}px`;
  return { position: "absolute" as const, left: "0", top: px(s.top), width: `${cssW.value}px`, height: px(s.height) };
});

let frame = 0;
let queued = false;
function paint() {
  frame = 0;
  queued = false;
  const canvas = canvasRef.value;
  if (!canvas) return;
  const w = pagePixels(cssW.value, props.dpr);
  const full = pagePixels(cssH.value, props.dpr);
  if (props.part?.height === 0) {
    strip.value = null;
    return releaseCanvas(canvas);
  }
  // A reflow moves what is painted across the page, so it needs all of it.
  const part = props.patch?.reflow.length ? undefined : props.part;
  const top = Math.min(part?.top ?? 0, full - 1);
  const h = Math.min(part?.height ?? full, full - top);
  // Set in the frame that paints: Vue moves the canvas before the browser shows it.
  strip.value = h === full ? null : { top, height: h, scale: props.scale, dpr: props.dpr };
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
  for (const f of list.fonts) wordFonts.request(resolveFont(f, 12));
  const k = props.scale * props.dpr;
  paintDisplayList(ctx, list, {
    scale: props.scale,
    dpr: props.dpr,
    resolveFont,
    kerned: runKerning(list),
    // Whole device pixels: a letter has the same pixels in every strip.
    ...(h === full ? {} : { origin: { x: 0, y: -top / props.dpr }, viewport: { x: -SPARE, y: top / k - SPARE, w: props.widthPt + 2 * SPARE, h: h / k + 2 * SPARE } }),
  });
  if (props.patch) reflowPainted(ctx, canvas, props.patch, props.scale * props.dpr, props.widthPt);
}

/** The typed paragraph's change of line count reflowed on the painted page: the
 * content below it moved, a grown table row stretched. Device pixels; the canvas copies
 * itself (a canvas drawn onto itself is drawn as it was before the call). */
function reflowPainted(ctx: CanvasRenderingContext2D, canvas: HTMLCanvasElement, patch: TypedPatch, k: number, widthPt: number) {
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.fillStyle = "#ffffff";
  // A picture is taken from the page as it was before the steps.
  const copied = patch.reflow.some((s) => s.kind === "picture");
  const before = copied ? document.createElement("canvas") : canvas;
  if (copied) {
    Object.assign(before, { width: canvas.width, height: canvas.height });
    before.getContext("2d")?.drawImage(canvas, 0, 0);
  }
  for (const s of patch.reflow) {
    if (s.kind !== "move") {
      ctx.drawImage(s.kind === "picture" ? before : canvas, s.from.x * k, s.from.y * k, s.from.w * k, s.from.h * k, s.to.x * k, s.to.y * k, s.to.w * k, s.to.h * k);
      continue;
    }
    const x = Math.max(0, (s.x0 ?? 0) * k);
    const w = Math.min(widthPt * k, (s.x1 ?? widthPt) * k) - x;
    const y = s.y * k;
    const dy = s.dy * k;
    const bottom = Math.min(s.bottom * k, canvas.height);
    const end = Math.min(s.end * k, canvas.height);
    if (w <= 0 || end <= y) continue;
    // Moving down, what would pass `bottom` is not copied.
    const h = Math.min(end, dy > 0 ? bottom - dy : end) - y;
    if (h > 0) ctx.drawImage(canvas, x, y, w, h, x, y + dy, w, h);
    // The room the content left: above it when it moved down, below it when it moved up.
    if (dy > 0) ctx.fillRect(x, y, w, Math.min(dy, bottom - y));
    else ctx.fillRect(x, end + dy, w, -dy);
  }
  if (copied) releaseCanvas(before);
}

/** What the reflow of the painted page depends on (a repaint when it changes). */
const reflowKey = computed(() => {
  const p = props.patch;
  return p?.reflow.length ? JSON.stringify(p.reflow) : "";
});

function schedule() {
  if (queued) return;
  if (typeof requestAnimationFrame === "undefined") return paint();
  queued = true;
  const id = requestAnimationFrame(paint);
  if (queued) frame = id;
}

watch(
  () => [props.list, props.scale, props.dpr, props.widthPt, props.heightPt, props.part] as const,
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

watch(reflowKey, () => schedule());

let offFonts: (() => void) | null = null;
onMounted(() => {
  schedule();
  showList(props.list);
  offFonts = wordFonts.onLoaded(schedule);
});
onBeforeUnmount(() => {
  offFonts?.();
  if (frame && typeof cancelAnimationFrame !== "undefined") cancelAnimationFrame(frame);
  // Its pixels go now, not when the detached element is collected.
  releaseCanvas(canvasRef.value);
  if (props.list) pictures.hide(props.list);
});

const outline = (r: DocxPtRect) => `M${r.x} ${r.y}h${r.w}v${r.h}h${-r.w}z`;
const markStyle = (r: DocxPtRect) => ({
  left: `${r.x * props.scale}px`,
  top: `${r.y * props.scale}px`,
  width: `${Math.max(1, r.w * props.scale)}px`,
  height: `${Math.max(1, r.h * props.scale)}px`,
});
</script>

<template>
  <div
    class="word-page"
    :class="[{ 'word-page--thumb': thumb, 'word-page--asked': outlined }, outlined ? placeClass?.page : '']"
    :style="{ width: `${cssW}px`, height: `${cssH}px` }"
    :data-page="page"
    :data-painted="list ? 'true' : 'false'"
  >
    <canvas ref="canvasRef" class="word-page-canvas" :style="canvasStyle" />
    <template v-if="!thumb">
      <div
        v-for="(m, i) in marks"
        :key="i"
        class="word-page-mark"
        :class="[`word-page-mark--${m.kind}`, m.kind === 'ref' ? placeClass?.mark : '']"
        :data-mark="m.kind"
        :data-phase="m.phase"
        :style="markStyle(m.rect)"
      >{{ m.text }}</div>
      <!-- As the canvas is painted: at the scale, from the corner. The page's own size is not whole pixels, and would be fitted. -->
      <svg v-if="patch" class="word-page-patch" data-patch="true" :width="cssW" :height="cssH" :viewBox="`0 0 ${cssW / scale} ${cssH / scale}`">
        <clipPath v-if="patch.clip" :id="clipId">
          <rect :x="patch.clip.x" :y="patch.clip.y" :width="patch.clip.w" :height="patch.clip.h" />
        </clipPath>
        <template v-for="(c, i) in patch.covers" :key="`cover-${i}`">
          <clipPath v-if="c.holes.length" :id="`${clipId}-${i}`">
            <path :d="[c.rect, ...c.holes].map(outline).join('')" clip-rule="evenodd" />
          </clipPath>
          <rect :x="c.rect.x" :y="c.rect.y" :width="c.rect.w" :height="c.rect.h" fill="#fff" data-cover="true" :clip-path="c.holes.length ? `url(#${clipId}-${i})` : undefined" />
        </template>
        <g>
          <template v-for="behind in [true, false]" :key="`${behind}`">
            <template v-for="(b, i) in patch.bars" :key="i">
              <rect v-if="b.behind === behind" :x="b.rect.x" :y="b.rect.y" :width="b.rect.w" :height="b.rect.h" :fill="b.color" :clip-path="patch.clip ? `url(#${clipId})` : undefined" data-bar="true" />
            </template>
            <template v-if="behind">
              <text v-for="(pieces, i) in patch.texts" :key="i" class="word-page-patch-text" :x="pieces[0].x" :y="pieces[0].y" :clip-path="patch.clip ? `url(#${clipId})` : undefined">
                <tspan
                  v-for="(p, k) in pieces"
                  :key="k"
                  :class="{ 'word-page-patch-comp': p.comp }"
                  :data-comp="p.comp ? 'true' : undefined"
                  :x="p.x"
                  :y="p.y"
                  :style="{ font: kernedFont(`${p.font}, 'Noto Sans', sans-serif`, !!p.kern), letterSpacing: p.spacing ? `${p.spacing}px` : undefined, fontKerning: p.kern ? 'normal' : 'none' }"
                  :fill="p.color"
                  >{{ p.text }}</tspan
                >
              </text>
            </template>
          </template>
        </g>
      </svg>
      <div
        v-if="caret"
        :key="`caret-${caretKey ?? 0}`"
        class="word-page-caret"
        data-caret="true"
        :style="{ left: `${caret.x * scale}px`, top: `${caret.y * scale}px`, height: `${Math.max(1, caret.h * scale)}px` }"
      />
    </template>
  </div>
</template>

<style scoped>
.word-page {
  position: relative;
  background: #fff;
  box-shadow: 0 1px 3px rgba(0, 0, 0, 0.18), 0 4px 14px rgba(0, 0, 0, 0.1);
}

.word-page.word-page--asked {
  outline: 2px solid var(--ao-color-primary);
  outline-offset: 2px;
}

.word-page--thumb {
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.2);
}

.word-page-canvas {
  display: block;
}

.word-page-caret {
  position: absolute;
  width: 1.5px;
  margin-left: -0.75px;
  background: #000;
  pointer-events: none;
  animation: word-caret-blink 1.06s step-end infinite;
}

@keyframes word-caret-blink {
  50% {
    opacity: 0;
  }
}

@media (prefers-reduced-motion: reduce) {
  .word-page-caret {
    animation: none;
  }
}

.word-page-patch {
  position: absolute;
  left: 0;
  top: 0;
  pointer-events: none;
}

.word-page-patch-text {
  white-space: pre;
  /* As a canvas draws it at any zoom: letters stand where the layout has them, not on whole pixels. */
  text-rendering: geometricPrecision;
}

.word-page-patch-comp {
  text-decoration: underline;
}

.word-page-mark {
  position: absolute;
  pointer-events: none;
  border-radius: 1px;
  mix-blend-mode: multiply;
}

.word-page-mark--find {
  background: rgba(255, 213, 0, 0.45);
}

.word-page-mark--current {
  background: rgba(255, 140, 0, 0.6);
  outline: 1px solid rgba(200, 90, 0, 0.9);
}

.word-page-mark--ref {
  background: rgba(255, 213, 0, 0.5);
  outline: 1px solid rgba(214, 160, 0, 0.9);
}

.word-page-mark--sel {
  background: rgba(50, 120, 255, 0.3);
}

/* A commented range, stronger for the focused card. */
.word-page-mark--comment {
  background: rgba(255, 196, 0, 0.22);
}

.word-page-mark--commentActive {
  background: rgba(255, 176, 0, 0.42);
}
</style>
