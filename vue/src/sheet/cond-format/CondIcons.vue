<script setup lang="ts">
/** The icons of a set side by side, drawn as in a cell. */
import { iconCount, ICON_SETS, paintGraphic } from "amba-office-render";
import { onMounted, ref, watch } from "vue";

const props = defineProps<{ set: string; reverse?: boolean }>();
const canvas = ref<HTMLCanvasElement | null>(null);
const STEP = 16;

function draw() {
  const c = canvas.value;
  const ctx = c?.getContext("2d");
  if (!c || !ctx) return;
  const n = iconCount(props.set);
  const dpr = window.devicePixelRatio || 1;
  c.width = n * STEP * dpr;
  c.height = STEP * dpr;
  c.style.width = `${n * STEP}px`;
  c.style.height = `${STEP}px`;
  ctx.scale(dpr, dpr);
  const set = Math.max(0, ICON_SETS.findIndex(([name]) => name === props.set));
  for (let i = 0; i < n; i++) paintGraphic(ctx, { kind: "icon", set, index: props.reverse ? n - 1 - i : i }, i * STEP - 1, 0, STEP, STEP);
}
onMounted(draw);
watch(() => [props.set, props.reverse], draw);
</script>

<template>
  <canvas ref="canvas" class="ao:block" aria-hidden="true"></canvas>
</template>
