<script setup lang="ts">
/**
 * The toolbar over a sheet, drawn from `useSheetTools`: for the `bar` slot of `SheetEditor`. The `status` slot is
 * shown beside the tabs, with every tab; `control-<id>` slots draw a host's own `custom` controls.
 */
import { computed, onBeforeUnmount, toValue } from "vue";
import { ZoomControl } from "../grid-controls";
import { OfficeToolTabs } from "../tool-tabs";
import type { SheetToolbarModel } from "./useSheetTools";

const props = defineProps<{ tools: SheetToolbarModel }>();
const { shell } = props.tools;
shell.helpInToolbar.value = true;
onBeforeUnmount(() => (shell.helpInToolbar.value = false));
const setup = computed(() => toValue(shell.host.toolbar));

/** The find box takes the focus itself. */
let finding = false;
function run(id: string, value?: string) {
  finding = id === "find";
  props.tools.run(id, value);
}
function done() {
  if (!finding) shell.focusGrid();
  finding = false;
}
</script>

<template>
  <OfficeToolTabs :tabs="tools.tabs.value" :end="tools.end.value" :help="shell.editHelp.value" :setup="setup" :disabled="tools.disabled.value" @run="run" @done="done" @pointerenter="tools.refresh" @focusin="tools.refresh">
    <template #control-zoom><ZoomControl :pct="shell.zoom.pct.value" :options="shell.zoom.options.value" @set="shell.zoom.set" /></template>
    <template v-for="(_, name) in $slots" #[name]="sp"><slot :name="name" v-bind="sp" /></template>
  </OfficeToolTabs>
</template>
