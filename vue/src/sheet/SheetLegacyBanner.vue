<script setup lang="ts">
/**
 * The strip under the formula row of a legacy file. One opened read-only (`.ods`): one button
 * that saves an editable .xlsx copy, the details in a [?] tip. An `.xls` or `.xlsb` (edited and
 * saved in its own format, `editable`): a quiet note, the same copy button, and the [?] tip
 * listing what is not saved to that format yet.
 */
import { HelpTip } from "../help-tip";
import { Icon } from "../icon";
import type { SheetTextKey, SheetTextParams } from "./sheetEditPorts";

defineProps<{
  /** The file's extension with its dot, for the tip. */
  ext: string;
  /** A binary `.xlsb` names its own format; its [?] tip lists what it saves. */
  xlsb?: boolean;
  busy?: boolean;
  editable?: boolean;
  /** The host's texts. */
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
}>();
defineEmits<{ (e: "saveAs"): void }>();
</script>

<template>
  <div class="ao:flex ao:items-center ao:gap-2 ao:px-3 ao:py-1 ao:text-xs ao:border-b ao:border-border ao:bg-muted ao:shrink-0" data-testid="canvas-legacy-banner">
    <span class="ao:text-muted-foreground ao:whitespace-nowrap" data-testid="canvas-legacy-note">{{ editable ? text(xlsb ? "canvas_xlsb_note" : "canvas_xls_note") : text("canvas_edit_readonly") }}</span>
    <button
      type="button"
      class="ao:inline-flex ao:items-center ao:gap-1 ao:rounded-md ao:border ao:border-border ao:px-2 ao:py-0.5 ao:hover:bg-muted ao:disabled:opacity-50"
      :disabled="busy"
      data-testid="canvas-legacy-save-as"
      @click="$emit('saveAs')"
    >
      <Icon icon="mdi:content-save-edit-outline" width="14" />
      {{ editable ? text("canvas_xls_save_copy") : text("canvas_legacy_save_as") }}
    </button>
    <HelpTip :text="editable ? text(xlsb ? 'canvas_xlsb_tip' : 'canvas_xls_tip') : text('canvas_legacy_tip', { ext })" testid="canvas-legacy-help" side="bottom" />
  </div>
</template>
