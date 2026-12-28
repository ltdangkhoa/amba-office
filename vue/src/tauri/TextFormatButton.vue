<script setup lang="ts">
/** How a `.csv` or `.tsv` file is read, at the end of the sheet's footer: a button with the choices. */
import type { SheetMenuItem } from "../sheet";
import type { useTextFormat } from "./textFormat";

const props = defineProps<{ text: ReturnType<typeof useTextFormat>; tip: string; cutTip: string }>();
const emit = defineEmits<{ (e: "menu", at: { x: number; y: number; items: SheetMenuItem[] }): void }>();

function open(e: MouseEvent) {
  const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
  emit("menu", { x: box.left, y: box.top, items: props.text.menu() });
}
</script>

<template>
  <button v-if="text.label.value" type="button" class="text-format" :class="{ warn: text.cut.value }" :title="text.cut.value ? `${tip}\n${cutTip}` : tip" aria-haspopup="menu" data-testid="text-format" @mousedown.prevent @click="open">
    {{ text.label.value }}
  </button>
</template>

<style scoped>
.text-format {
  flex: none;
  min-height: 28px;
  margin-left: auto;
  padding: 0 12px;
  border: 0;
  background: none;
  color: var(--ao-color-muted-foreground);
  font: inherit;
  font-size: 12px;
  white-space: pre;
  cursor: pointer;
}

.text-format:hover {
  color: var(--ao-color-foreground);
}

.text-format:focus-visible {
  outline: 2px solid var(--ao-color-ring);
  outline-offset: -2px;
}

.text-format.warn {
  color: var(--ao-color-warning);
}
</style>
