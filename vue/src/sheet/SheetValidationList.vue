<script setup lang="ts">
/** The ▾ button and list of the selected cell's rule, for the `overlay-front` slot of `SheetEditor`. */
import { ValidationDropdown } from "../grid-controls";
import type { SheetShell } from "./useSheetShell";
import type { SheetValidation } from "./useSheetValidation";

defineProps<{ shell: Pick<SheetShell, "activeBoxes" | "editor" | "grid">; validation: SheetValidation }>();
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
</template>
