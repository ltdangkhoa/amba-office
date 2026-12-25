<script setup lang="ts">
/**
 * The confirm dialog of cleaning the file (`useSheetTidy`): what is removed, in two kinds. Cells
 * formatted like their row or column always go; cells with a format of their own go only when ticked,
 * with a plain note of what that changes and a [?] tip. The counts are the texts of `tidy.counts()`.
 * Draw it in a `dialogs` slot of `SheetEditor` while `tidy.confirming` is true.
 */
import { nextTick, onMounted, ref } from "vue";
import { HelpTip } from "../help-tip";
import type { SheetTextKey, SheetTextParams } from "./sheetEditPorts";

defineProps<{
  same: string;
  own: string;
  styles: string;
  /** There are cells with a format of their own. */
  hasOwn: boolean;
  /** The host's texts. */
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
}>();
const includeOwn = defineModel<boolean>("includeOwn", { required: true });
const emit = defineEmits<{ (e: "confirm"): void; (e: "cancel"): void }>();
const ok = ref<HTMLButtonElement | null>(null);

onMounted(() => nextTick(() => ok.value?.focus()));

function onKey(e: KeyboardEvent) {
  e.stopPropagation();
  if (e.key === "Escape") {
    e.preventDefault();
    emit("cancel");
  }
}
</script>

<template>
  <div class="canvas-tidy-dialog" role="dialog" :aria-label="text('canvas_tidy_confirm_title')" data-testid="canvas-tidy-dialog" @keydown="onKey">
    <div class="canvas-tidy-title">{{ text("canvas_tidy_confirm_title") }}</div>
    <p class="canvas-tidy-body" data-testid="canvas-tidy-body">{{ text("canvas_tidy_confirm_body") }}</p>
    <ul class="canvas-tidy-list">
      <li data-testid="canvas-tidy-same">{{ text("canvas_tidy_same", { n: same }) }}</li>
      <li v-if="hasOwn">
        <label class="canvas-tidy-own">
          <input v-model="includeOwn" type="checkbox" data-testid="canvas-tidy-own" />
          <span>{{ text("canvas_tidy_own", { n: own }) }}</span>
          <HelpTip :text="text('canvas_tidy_own_tip')" testid="canvas-tidy-own-help" side="bottom" />
        </label>
        <div class="canvas-tidy-note" data-testid="canvas-tidy-own-note">{{ text("canvas_tidy_own_note") }}</div>
      </li>
      <li data-testid="canvas-tidy-styles">{{ text("canvas_tidy_styles", { n: styles }) }}</li>
    </ul>
    <div class="canvas-tidy-buttons">
      <button type="button" class="canvas-tidy-btn" data-testid="canvas-tidy-cancel" @click="emit('cancel')">{{ text("canvas_structure_cancel") }}</button>
      <button ref="ok" type="button" class="canvas-tidy-btn primary" data-testid="canvas-tidy-confirm" @click="emit('confirm')">{{ text("canvas_tidy_confirm_ok") }}</button>
    </div>
  </div>
</template>

<style scoped>
.canvas-tidy-dialog {
  position: absolute;
  top: 40px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 20;
  display: flex;
  flex-direction: column;
  gap: 6px;
  box-sizing: border-box;
  width: min(460px, calc(100% - 32px));
  padding: 10px 12px;
  font-size: 13px;
  background: var(--ao-color-card);
  color: var(--ao-color-foreground);
  border: 1px solid var(--ao-color-border);
  border-radius: 6px;
  box-shadow: 0 6px 20px rgb(0 0 0 / 18%);
}

.canvas-tidy-title {
  font-weight: 500;
}

.canvas-tidy-body {
  margin: 0;
  font-size: 12px;
  line-height: 1.45;
}

.canvas-tidy-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
  margin: 0;
  padding: 0 0 0 16px;
  font-size: 12px;
  list-style: disc;
}

.canvas-tidy-own {
  display: flex;
  align-items: flex-start;
  gap: 8px;
}

.canvas-tidy-own input {
  margin: 0;
}

.canvas-tidy-note {
  margin: 2px 0 0 22px;
  font-size: 12px;
  color: var(--ao-color-muted-foreground);
}

.canvas-tidy-buttons {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding-top: 4px;
}

.canvas-tidy-btn {
  margin: 0;
  padding: 2px 10px;
  font-family: inherit;
  font-size: 12px;
  color: inherit;
  background: transparent;
  border: 1px solid var(--ao-color-border);
  border-radius: 4px;
}

.canvas-tidy-btn.primary {
  background: var(--ao-color-primary);
  color: #fff;
  border-color: var(--ao-color-primary);
}
</style>
