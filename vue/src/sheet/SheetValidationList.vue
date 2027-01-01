<script setup lang="ts">
/** The ▾ button, list and input message of the selected cell's rule, for the `overlay-front` slot of `SheetEditor`. */
import { computed } from "vue";
import { ValidationDropdown } from "../grid-controls";
import type { SheetShell } from "./useSheetShell";
import type { SheetValidation } from "./useSheetValidation";

const props = defineProps<{ shell: Pick<SheetShell, "activeBoxes" | "editor" | "grid">; validation: SheetValidation }>();

const WIDTH = 220;
/** Under the cell, moved in from the right edge; above it in the last rows. */
const place = computed(() => {
  const b = props.shell.activeBoxes.value[0];
  if (!b || !props.validation.message.value || props.validation.open.value) return null;
  const view = props.shell.grid.view.value;
  const left = `${Math.max(0, Math.min(b.left + 12, view.width - WIDTH))}px`;
  const below = b.top + b.height + 4;
  const up = view.height - below < 70 && b.top > 70;
  return { left, maxWidth: `${WIDTH}px`, ...(up ? { top: `${b.top - 4}px`, transform: "translateY(-100%)" } : { top: `${below}px` }) };
});
</script>

<template>
  <ValidationDropdown
    v-if="validation.hasList.value && shell.activeBoxes.value[0] && !shell.editor.editing.value"
    :box="shell.activeBoxes.value[0]"
    :items="validation.rule.value!.items"
    :open="validation.open.value"
    :index="validation.index.value"
    :view-width="shell.grid.view.value.width"
    :view-height="shell.grid.view.value.height"
    @toggle="validation.toggle()"
    @pick="(i: number) => void validation.pick(i)"
    @hover="(i: number) => (validation.index.value = i)"
  />
  <div
    v-if="place"
    class="ao:absolute ao:z-3 ao:box-border ao:py-[5px] ao:px-[8px] ao:text-[12px] ao:whitespace-pre-wrap ao:break-words ao:pointer-events-none ao:text-foreground ao:bg-card ao:border ao:border-border ao:rounded-[4px] ao:[box-shadow:0_4px_14px_rgb(0_0_0/0.22)]"
    role="note"
    data-testid="canvas-validation-message"
    :style="place"
  ><b v-if="validation.message.value!.title" class="ao:block">{{ validation.message.value!.title }}</b>{{ validation.message.value!.text }}</div>
</template>
