<script setup lang="ts">
/**
 * The canvas grid's formula row: Name box | fx | formula over all the remaining width (a second
 * view of the cell editor's session). At the right end sit small icon chips, each with its
 * explanation on hover: how to edit (without a toolbar, which has that), the wide-freeze note, and
 * the host's own (`chips` slot).
 * "Read-only" is the one chip with text: the user can act on it.
 */
import { computed } from "vue";
import { FormulaBar, type NameBoxPort } from "../formula-bar";
import { HelpTip } from "../help-tip";
import type { SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import type { SheetEditor } from "./useSheetEditor";
import type { useSheetFormulaHints } from "./useSheetFormulaHints";
import type { useSheetFormulaPoint } from "./useSheetFormulaPoint";

const props = defineProps<{
  coordinate: string;
  value: string;
  /** The value is the anchor formula of a spill the cell was spilled into: shown dimmed. */
  dimmed?: boolean;
  editor: SheetEditor;
  point: ReturnType<typeof useSheetFormulaPoint>;
  hints: ReturnType<typeof useSheetFormulaHints>;
  frozenLoose: boolean;
  /** How to edit; empty when the toolbar says it. */
  help: string;
  /** The host shows the one lock badge elsewhere: no lock chip here. */
  lockShownElsewhere?: boolean;
  /** The host has chips of its own: the box shows for them alone too. */
  hasChips?: boolean;
  /** The defined names, for the name box. */
  names?: NameBoxPort;
  /** The host's texts. */
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
}>();
const emit = defineEmits<{ (e: "goto", row: number, col: number): void; (e: "named"): void; (e: "key", ev: KeyboardEvent): void }>();

const lock = computed(() => props.editor.locked.value && !props.lockShownElsewhere);
const busy = computed(() => props.editor.editable.value && !props.editor.locked.value && props.editor.readOnly.value);
</script>

<template>
  <div class="canvas-topbar ao:flex ao:items-stretch ao:shrink-0 ao:min-w-0">
    <FormulaBar
      class="ao:grow ao:min-w-0" :coordinate="coordinate" :value="value" :dimmed="dimmed" navigable :names="names"
      :editable="editor.editable.value && !editor.readOnly.value" :editing="!!editor.editing.value" :runs="point.runs.value" :list-open="hints.open.value" :checking="editor.checking.value"
      @begin="editor.open(undefined, 'bar')" @input="(v: string) => (editor.draft.value = v)" @key="(e: KeyboardEvent) => emit('key', e)"
      @pointer="editor.onEditorPointer" @blur="editor.onEditorBlur" @commit="editor.commit(null)" @cancel="editor.cancel()" @goto="(r: number, c: number) => emit('goto', r, c)" @named="emit('named')"
    />
    <div v-if="lock || busy || help || frozenLoose || hasChips" class="canvas-chips ao:flex ao:items-center ao:gap-1.5 ao:pr-3 ao:bg-card ao:border-b ao:border-border ao:shrink-0" data-testid="canvas-chips">
      <span v-if="lock" class="canvas-readonly" data-testid="canvas-locked">{{ text("office_locked") }}</span>
      <HelpTip v-if="lock" :text="text('office_locked_tip')" testid="canvas-locked-tip" side="bottom" />
      <span v-else-if="busy" class="canvas-readonly" :title="text('canvas_edit_busy_tip')" data-testid="canvas-readonly">{{ text("canvas_edit_readonly") }}</span>
      <HelpTip v-if="help" :text="help" testid="canvas-edit-help" side="bottom" />
      <HelpTip v-if="frozenLoose" icon="mdi:snowflake-off" :label="text('canvas_frozen_wide')" :text="`${text('canvas_frozen_wide')}\n${text('canvas_frozen_wide_tip')}`" testid="canvas-frozen-wide" side="bottom" />
      <slot name="chips"></slot>
    </div>
  </div>
</template>

<style scoped>
.canvas-readonly {
  font-size: 12px;
  line-height: 1;
  padding: 3px 8px;
  border-radius: 999px;
  background: var(--ao-color-muted);
  color: var(--ao-color-muted-foreground);
  white-space: nowrap;
}
</style>
