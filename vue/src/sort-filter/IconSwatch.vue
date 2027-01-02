<script setup lang="ts">
/** An icon to filter by, as a small button. */
import { onMounted, ref } from "vue";
import { useOfficeI18n } from "../i18n";
import type { AutoFilterPort, FilterIcon } from "./sortFilter";

const props = defineProps<{ icon: FilterIcon; chosen: boolean; draw: NonNullable<AutoFilterPort["drawIcon"]> }>();
const { t } = useOfficeI18n();
const canvas = ref<HTMLCanvasElement | null>(null);
onMounted(() => canvas.value && props.draw(canvas.value, props.icon, 16));
</script>

<template>
  <button
    type="button"
    class="fp-icon ao:p-px ao:border ao:rounded-[4px]"
    :class="chosen ? 'ao:border-primary ao:ring-1 ao:ring-primary' : 'ao:border-border'"
    :data-set="icon.set"
    :data-index="icon.index"
    :aria-pressed="chosen"
    :aria-label="t('filter_icon_n', { n: icon.index + 1 })"
  >
    <canvas ref="canvas" class="ao:block" aria-hidden="true"></canvas>
  </button>
</template>
