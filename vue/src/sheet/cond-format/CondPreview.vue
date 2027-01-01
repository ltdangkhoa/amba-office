<script setup lang="ts">
/** How a rule paints a cell, in small. */
import { condHex, type CondKind, type CondStyle } from "amba-office-render";
import { computed } from "vue";
import CondIcons from "./CondIcons.vue";

const props = defineProps<{ kind?: CondKind | null; look: CondStyle | null }>();
const scale = computed(() => (props.kind && "scale" in props.kind ? props.kind.scale : null));
const box = computed(() => {
  const colors = scale.value?.colors.map((c) => `#${condHex(c)}`) ?? [];
  if (props.kind?.type === "colorScale") return { background: `linear-gradient(90deg, ${colors.join(", ")})` };
  if (props.kind?.type === "dataBar") return { background: `linear-gradient(90deg, ${colors[0]} 65%, transparent 65%)` };
  const s = props.look;
  if (!s || props.kind?.type === "iconSet") return {};
  const line = [s.underline && "underline", s.strike && "line-through"].filter(Boolean).join(" ");
  return {
    background: s.fill ? `#${s.fill}` : undefined,
    color: s.fontColor ? `#${s.fontColor}` : undefined,
    fontWeight: s.bold ? "bold" : undefined,
    fontStyle: s.italic ? "italic" : undefined,
    textDecoration: line || undefined,
  };
});
const letters = computed(() => !scale.value);
</script>

<template>
  <span class="cf-preview ao:inline-flex ao:items-center ao:justify-center ao:w-[56px] ao:h-[20px] ao:shrink-0 ao:overflow-hidden ao:text-[12px] ao:border ao:border-border ao:rounded-[3px]" :style="box" aria-hidden="true">
    <CondIcons v-if="kind?.type === 'iconSet'" :set="kind.scale.iconSet" :reverse="kind.scale.reverse" />
    <template v-else-if="letters">AaBb</template>
  </span>
</template>
