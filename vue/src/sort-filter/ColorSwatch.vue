<script setup lang="ts">
/** A colour to filter or to sort by, as a small button: `none` is written out. */
import { computed } from "vue";
import { useOfficeI18n } from "../i18n";

const props = defineProps<{
  /** The colour of a fill; otherwise that of a text. */
  cell: boolean;
  /** `FFEB9C`, or `none`. */
  color: string;
  chosen: boolean;
}>();
const { t } = useOfficeI18n();
const name = computed(() => (props.color !== "none" ? `#${props.color}` : t(props.cell ? "filter_color_none" : "filter_color_auto")));
</script>

<template>
  <button
    type="button"
    class="fp-color ao:h-[18px] ao:min-w-[18px] ao:px-[4px] ao:text-[11px] ao:border ao:rounded-[4px]"
    :class="chosen ? 'ao:border-primary ao:ring-1 ao:ring-primary' : 'ao:border-border'"
    :style="color === 'none' ? undefined : { backgroundColor: `#${color}` }"
    :data-cell="cell"
    :data-color="color"
    :aria-pressed="chosen"
    :title="name"
    :aria-label="name"
  >
    {{ color === "none" ? name : "" }}
  </button>
</template>
