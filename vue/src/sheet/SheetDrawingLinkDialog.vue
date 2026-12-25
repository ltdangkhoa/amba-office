<script setup lang="ts">
/**
 * The link box of a button, shape or picture on a sheet: a web address, or a place in the file (a
 * sheet and cell, or a defined name), and an optional tooltip, prefilled from the current link.
 * Enter saves, Esc cancels; Remove shows for an object that has a link. A problem with the typed link
 * shows under the fields. Draw it in a `dialogs` slot of `SheetEditor` while `link.dialog` is set.
 */
import { computed, nextTick, onMounted, reactive, ref } from "vue";
import { HelpTip } from "../help-tip";
import type { SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import type { SheetDrawingLinkEdit } from "./useSheetDrawingLinkEdit";

const props = defineProps<{
  link: SheetDrawingLinkEdit;
  /** The host's texts. */
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
}>();
const emit = defineEmits<{ (e: "done"): void }>();
const state = computed(() => props.link.dialog.value);
const form = reactive({ ...props.link.dialog.value!.form });
const busy = ref(false);
const first = ref<HTMLInputElement | HTMLSelectElement | null>(null);
/** The sheet list, with the sheet a link already names even when it is gone. */
const sheets = computed(() => (form.sheet && !props.link.sheetNames().includes(form.sheet) ? [form.sheet, ...props.link.sheetNames()] : props.link.sheetNames()));

onMounted(() => nextTick(() => first.value?.focus()));

async function save() {
  if (busy.value) return;
  busy.value = true;
  try {
    if (await props.link.save({ ...form })) emit("done");
  } finally {
    busy.value = false;
  }
}

async function remove() {
  if (!busy.value && (await props.link.remove())) emit("done");
}

function cancel() {
  props.link.close();
  emit("done");
}

function onKey(e: KeyboardEvent) {
  e.stopPropagation();
  if (e.key === "Escape") {
    e.preventDefault();
    cancel();
  } else if (e.key === "Enter" && !e.isComposing) {
    e.preventDefault();
    void save();
  }
}
</script>

<template>
  <div v-if="state" class="drawing-link-dialog" role="dialog" :aria-label="text('canvas_dlink_title', { name: state.title })" data-testid="drawing-link-dialog" @keydown="onKey" @mousedown.stop @pointerdown.stop>
    <div class="drawing-link-title">
      {{ text("canvas_dlink_title", { name: state.title }) }}
      <HelpTip :text="text('canvas_dlink_tip')" testid="drawing-link-help" side="bottom" />
    </div>
    <div class="drawing-link-tabs" role="tablist">
      <button type="button" role="tab" :aria-selected="form.mode === 'url'" :class="{ on: form.mode === 'url' }" data-testid="drawing-link-tab-url" @click="form.mode = 'url'">{{ text("canvas_dlink_web") }}</button>
      <button type="button" role="tab" :aria-selected="form.mode === 'place'" :class="{ on: form.mode === 'place' }" data-testid="drawing-link-tab-place" @click="form.mode = 'place'">{{ text("canvas_dlink_place") }}</button>
    </div>
    <input v-if="form.mode === 'url'" ref="first" v-model="form.url" type="text" class="drawing-link-field" spellcheck="false" autocomplete="off" :placeholder="text('canvas_dlink_url_placeholder')" :aria-label="text('canvas_dlink_web')" data-testid="drawing-link-url" />
    <div v-else class="drawing-link-place">
      <select ref="first" v-model="form.sheet" class="drawing-link-field grow" :aria-label="text('canvas_dlink_sheet')" data-testid="drawing-link-sheet">
        <option v-for="s in sheets" :key="s" :value="s">{{ s }}</option>
        <option value="">{{ text("canvas_dlink_defined_name") }}</option>
      </select>
      <input v-if="form.sheet" v-model="form.cell" type="text" class="drawing-link-field drawing-link-cell" spellcheck="false" autocomplete="off" :aria-label="text('canvas_dlink_cell')" data-testid="drawing-link-cell" />
      <input v-else v-model="form.name" type="text" class="drawing-link-field drawing-link-cell" spellcheck="false" autocomplete="off" :placeholder="text('canvas_dlink_name_placeholder')" :aria-label="text('canvas_dlink_defined_name')" data-testid="drawing-link-name" />
    </div>
    <label class="drawing-link-row">
      <span>{{ text("canvas_dlink_screentip") }}</span>
      <input v-model="form.tooltip" type="text" class="drawing-link-field grow" autocomplete="off" :placeholder="text('canvas_dlink_screentip_placeholder')" data-testid="drawing-link-tooltip" />
    </label>
    <div v-if="state.error" class="drawing-link-error" role="alert" data-testid="drawing-link-error">{{ state.error }}</div>
    <div class="drawing-link-buttons">
      <button v-if="state.hasLink" type="button" class="drawing-link-btn first" data-testid="drawing-link-remove" @click="remove">{{ text("canvas_dlink_remove") }}</button>
      <button type="button" class="drawing-link-btn" data-testid="drawing-link-cancel" @click="cancel">{{ text("canvas_structure_cancel") }}</button>
      <button type="button" class="drawing-link-btn primary" :disabled="busy" data-testid="drawing-link-save" @click="save">{{ text("canvas_dlink_save") }}</button>
    </div>
  </div>
</template>

<style scoped>
.drawing-link-dialog {
  position: absolute;
  top: 40px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 20;
  display: flex;
  flex-direction: column;
  gap: 8px;
  box-sizing: border-box;
  width: min(380px, calc(100% - 32px));
  padding: 10px 12px;
  font-size: 13px;
  background: var(--ao-color-card);
  color: var(--ao-color-foreground);
  border: 1px solid var(--ao-color-border);
  border-radius: 6px;
  box-shadow: 0 6px 20px rgb(0 0 0 / 18%);
}

.drawing-link-title {
  display: flex;
  align-items: center;
  gap: 4px;
  font-weight: 500;
}

.drawing-link-tabs {
  display: flex;
  gap: 4px;
}

.drawing-link-tabs button {
  margin: 0;
  padding: 2px 10px;
  font-family: inherit;
  font-size: 12px;
  color: var(--ao-color-muted-foreground);
  background: transparent;
  border: 1px solid var(--ao-color-border);
  border-radius: 4px;
}

.drawing-link-tabs button.on {
  color: var(--ao-color-foreground);
  border-color: var(--ao-color-primary);
}

.drawing-link-place {
  display: flex;
  gap: 8px;
}

.drawing-link-field {
  box-sizing: border-box;
  min-width: 0;
  margin: 0;
  padding: 4px 6px;
  font-family: inherit;
  font-size: 13px;
  color: inherit;
  background: transparent;
  border: 1px solid var(--ao-color-border);
  border-radius: 4px;
}

.drawing-link-field.grow {
  flex-grow: 1;
}

.drawing-link-cell {
  width: 110px;
}

.drawing-link-row {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
}

.drawing-link-error {
  font-size: 12px;
  color: var(--ao-color-destructive);
}

.drawing-link-buttons {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  padding-top: 4px;
}

.drawing-link-btn {
  margin: 0;
  padding: 2px 10px;
  font-family: inherit;
  font-size: 12px;
  color: inherit;
  background: transparent;
  border: 1px solid var(--ao-color-border);
  border-radius: 4px;
}

.drawing-link-btn.first {
  margin-inline-end: auto;
}

.drawing-link-btn:disabled {
  opacity: 0.5;
}

.drawing-link-btn.primary {
  background: var(--ao-color-primary);
  color: #fff;
  border-color: var(--ao-color-primary);
}
</style>
