<script setup lang="ts">
/**
 * The assembled spreadsheet editor: formula row, canvas grid with its overlay and in-cell editor,
 * find bar, notices and sheet tabs, drawn from a `useSheetShell` model whose `attach` has run.
 * The grid scrolls in a native scroll container; a sticky canvas the size of the viewport paints
 * the cells, an HTML layer on top holds the selection and the editor.
 *
 * Slots, in the order they are drawn: `bar` over the formula row, `chips` at its right end
 * (`has-chips`: the chip box shows for them alone too), `dialogs-first`, `find-extra` (the replace
 * row, in the find bar), `dialogs`, `notice-action`, `overlay-back` under the selection,
 * `overlay-middle` between the ranges and the active cell, `overlay-front` between the active cell
 * and the editing overlay, `dock` beside the grid, `footer-end` after the tabs, `footer-file` after it. They get no props:
 * the host has the shell. A viewer (`viewer` of the port) has no `bar`, `chips`, `find-extra` and `footer-end`. Overlay content is placed in view pixels (`boxStyle`).
 */
import { computed } from "vue";
import { colLetters, gridCellText } from "amba-office-render";
import { CellFindBar } from "../find";
import { FormulaHintPopup } from "../formula-bar";
import { SheetTabBar, type SheetTabMenuRequest } from "../sheet-tabs";
import SheetEditOverlay from "./SheetEditOverlay.vue";
import SheetKeptBar from "./SheetKeptBar.vue";
import SheetLegacyBanner from "./SheetLegacyBanner.vue";
import SheetLoading from "./SheetLoading.vue";
import SheetTopBar from "./SheetTopBar.vue";
import { useSheetComputedNote } from "./useSheetComputedNote";
import { boxStyle } from "./useSheetOverlayBoxes";
import type { SheetShell } from "./useSheetShell";

// The shell is one object for the component's life; its parts are refs and calls.
const props = defineProps<{ shell: SheetShell; hasChips?: boolean }>();
const { host, text, grid, sel, editor, editorView, point, hints, fill, find, ports, pointer, guard, calculation } = props.shell;
const { geometry, view, zoom } = grid;
// What a screen reader says for the active cell: its address, and the note on its value.
const note = useSheetComputedNote(props.shell);
const cellName = computed(() => (note.value ? `${props.shell.coordinate.value}, ${note.value.label}` : props.shell.coordinate.value));
// A viewer has no field: the scroller takes the focus and has this name, and a move says the cell with the text it shows.
const spokenCell = computed(() => {
  const ref = props.shell.activeRef.value;
  return [cellName.value, ref ? gridCellText(ref, false) : ""].filter(Boolean).join(" ");
});

const fileExt = () => {
  const name = host.file.name();
  return name.slice(name.lastIndexOf("."));
};
const tabsShown = computed(() => !props.shell.viewing || props.shell.navigator.value);
const openTabMenu = (r: SheetTabMenuRequest) => host.openMenu({ x: r.x, y: r.y, place: { kind: "cell", sheet: r.sheet, range: "A1" }, items: r.items });

// The scroller works in screen pixels; geometry and the overlay in view pixels (zoom 100 %).
const spacerStyle = computed(() => {
  const geo = geometry.value;
  return geo ? { width: `${geo.contentWidth * zoom.value}px`, height: `${geo.contentHeight * zoom.value}px` } : { width: "100%", height: "100%" };
});
const stageStyle = computed(() => ({ width: `${view.value.width * zoom.value}px`, height: `${view.value.height * zoom.value}px` }));
const overlayStyle = computed(() =>
  zoom.value === 1 ? undefined : { inset: "auto", left: "0", top: "0", width: `${view.value.width}px`, height: `${view.value.height}px`, transform: `scale(${zoom.value})`, transformOrigin: "0 0" },
);
/** A cell is edited: the field shows. */
const open = computed(() => !!editor.editing.value && !!editorView.layout.value);
const fieldStyle = computed(() => (open.value ? point.editorStyle(editorView.layout.value!.style) : editorView.standby.value));
</script>

<template>
  <div :ref="shell.root" class="canvas-sheet-viewer ao:flex ao:flex-col ao:h-full" data-testid="canvas-sheet-viewer" @copy="shell.copiedText" @cut="shell.copiedText">
    <slot v-if="!shell.viewing" name="bar"></slot>
    <SheetTopBar
      v-if="!shell.viewing"
      :coordinate="shell.coordinate.value"
      :value="shell.activeValue.value"
      :dimmed="shell.dimmed.value"
      :editor="editor"
      :point="point"
      :hints="hints"
      :frozen-loose="grid.frozenLoose.value"
      :help="shell.helpInToolbar.value ? '' : shell.editHelp.value"
      :lock-shown-elsewhere="host.lockShownElsewhere()"
      :has-chips="hasChips"
      :names="shell.nameBox"
      :text="text"
      @goto="shell.goTo"
      @named="shell.focusGrid"
      @key="shell.onBarKey"
    >
      <template #chips><slot name="chips"></slot></template>
    </SheetTopBar>
    <SheetLegacyBanner v-if="shell.legacy.value && !shell.viewing" :ext="fileExt()" :xlsb="host.file.binaryExt() === '.xlsb'" :editable="!host.readOnlyFormat()" :text="text" @save-as="shell.saveCopy" />

    <div class="canvas-body">
      <!-- Over the grid, not above it: a notice coming or going never shifts the cells. -->
      <slot name="dialogs-first"></slot>
      <CellFindBar v-if="find.shown.value && !shell.viewing" :find="find" :replace="shell.replace" :editable="editor.editable.value">
        <slot name="find-extra"></slot>
      </CellFindBar>
      <slot name="dialogs"></slot>
      <div v-if="shell.notice.value" class="canvas-notice" :class="{ warn: shell.noticeTone.value === 'warn', 'one-line': shell.noticeSheet.value }" role="status" data-testid="canvas-notice">
        {{ shell.notice.value }}
        <slot name="notice-action"></slot>
      </div>
      <div v-else-if="editor.grown.value" class="canvas-notice" role="status" data-testid="canvas-table-grown">
        {{ text("canvas_table_grown", { col: colLetters(editor.grown.value.col + 1) }) }}
        <button type="button" class="notice-button" data-testid="canvas-table-grown-undo" @mousedown.prevent @click="editor.dropGrown">{{ text("canvas_table_grown_undo") }}</button>
      </div>

      <p v-if="shell.viewing" class="ao:sr-only" role="status" data-testid="canvas-cell-spoken">{{ spokenCell }}</p>

      <!-- A flex row: the field panel takes its width from the grid instead of covering it. -->
      <div class="canvas-dock">
        <div
          :ref="shell.scroller"
          class="canvas-scroller ao:grow"
          :tabindex="shell.viewing ? 0 : -1"
          :role="shell.viewing ? 'application' : undefined"
          :aria-label="shell.viewing ? cellName : undefined"
          data-testid="canvas-scroller"
          @focus="editorView.focusField"
          @keydown="shell.onKeyDown"
          @keyup="ports.settle()"
          @scroll.passive="editorView.onScroll"
          @wheel.passive="editorView.release"
          @contextmenu="ports.onContextMenu($event, shell.pointAt)"
          @paste="shell.onPaste"
          @pointerdown="pointer.onPointerDown"
          @mousedown="pointer.onMouseDown"
          @dblclick="guard.block() || pointer.onDoubleClick($event)"
          @mousemove.passive="shell.onHover(shell.cellUnder($event))"
          @mouseleave="shell.onHover(null)"
          @click="shell.onClick($event, shell.cellUnder($event))"
        >
          <div class="canvas-spacer" :style="spacerStyle">
            <div class="canvas-stage" :style="stageStyle">
              <canvas :ref="shell.canvas" class="canvas-paper" aria-hidden="true"></canvas>
              <div class="canvas-overlay" :style="overlayStyle">
                <slot name="overlay-back"></slot>
                <div v-for="(b, i) in shell.rangeBoxes.value" :key="`rng${i}`" class="grid-overlay sel-range" :style="boxStyle(b)"></div>
                <slot name="overlay-middle"></slot>
                <div
                  v-for="(b, i) in shell.activeBoxes.value"
                  :key="`act${i}`"
                  class="grid-overlay sel-active"
                  :class="{ 'read-only': editor.readOnly.value && !shell.viewing }"
                  :data-row="sel.active.value.row"
                  :data-col="sel.active.value.col"
                  :style="boxStyle(b)"
                ></div>
                <slot name="overlay-front"></slot>
                <SheetEditOverlay :text="text" :ref-boxes="point.boxes.value" :mirror="point.mirrorOf(editorView.layout.value)" :editor-el="editorView.input.value" :handle="fill.handle.value" :preview="fill.preview.value"
                  :tip="fill.tip.value" @handle-down="fill.onDown" @handle-dbl-click="fill.onDblClick" />
                <!-- One element for its whole life: see `useSheetEditorView`. Its text is written there, never here. -->
                <textarea
                  v-if="!shell.viewing"
                  :ref="shell.editorView.input"
                  rows="1"
                  :data-mode="open ? editor.mode.value : undefined"
                  :data-hidden="editorView.layout.value?.hidden || undefined"
                  :class="open ? 'canvas-cell-editor' : 'canvas-cell-standby'"
                  :data-testid="open ? 'canvas-cell-editor' : undefined"
                  :data-edit-session="open ? '' : undefined"
                  spellcheck="false"
                  autocomplete="off"
                  :aria-label="cellName"
                  :style="fieldStyle"
                  @beforeinput="editorView.onBeforeInput"
                  @input="editorView.onInput"
                  @compositionstart="editorView.onCompositionStart"
                  @compositionend="editorView.onCompositionEnd"
                  @keydown="editorView.onKeyDown"
                  @keyup="editorView.onKeyUp"
                  @blur="editorView.onBlur"
                  @pointerdown.stop="editorView.onPointerDown"
                  @mousedown.stop
                  @contextmenu="editorView.onContextMenu"
                  @dblclick.stop
                ></textarea>
              </div>
              <SheetLoading :text="text" :opening="grid.opening.value" :reading="grid.readingWhole.value" :error="grid.error.value" />
            </div>
          </div>
        </div>
        <slot name="dock"></slot>
      </div>
      <SheetKeptBar :kept="shell.kept" :text="text" />
    </div>

    <!-- The function list / argument hint: `useSheetFormulaHints` is its port. -->
    <FormulaHintPopup :hints="hints" />

    <div v-if="tabsShown || calculation.waits.value || $slots['footer-file']" class="canvas-footer ao:flex ao:items-stretch ao:min-w-0 ao:shrink-0">
      <SheetTabBar v-if="tabsShown" class="ao:grow ao:shrink ao:basis-0 ao:min-w-0" :model="shell.tabBar" :busy-tip="text('canvas_edit_busy_tip')" hold-focus
        @request-context-menu="openTabMenu"
        @focus-grid="!editor.editing.value && shell.focusGrid()" />
      <div v-if="calculation.waits.value" class="canvas-calculate" role="status" :title="text('canvas_calculate_tip')" data-testid="canvas-values-wait">
        <span>{{ text("canvas_values_wait") }}</span>
        <button v-if="calculation.offered.value && !shell.viewing" type="button" :disabled="calculation.running.value" data-testid="canvas-calculate" @mousedown.prevent @click="calculation.calculate">{{ text("canvas_calculate") }}</button>
      </div>
      <slot v-if="!shell.viewing" name="footer-end"></slot>
      <slot name="footer-file"></slot>
    </div>
  </div>
</template>

<style scoped>
/* First, so a rule below for one kind of box (its pointer events) wins. */
.grid-overlay {
  position: absolute;
  pointer-events: none;
}

.canvas-sheet-viewer {
  background: var(--ao-color-card);
  color: var(--ao-color-foreground);
  /* `clip`, not `hidden`: focusing a sheet tab must not scroll the whole viewer sideways. */
  overflow: clip;
  min-width: 0;
}

.canvas-topbar {
  overflow: clip;
}

.canvas-calculate {
  display: flex;
  flex: none;
  align-items: center;
  gap: 8px;
  padding: 0 12px;
  border-top: 1px solid var(--ao-color-border);
  background: var(--ao-color-muted);
  font-size: 12px;
  color: var(--ao-color-warning-strong);
  white-space: nowrap;
}

.canvas-calculate button {
  padding: 2px 8px;
  border: 1px solid var(--ao-color-border);
  border-radius: 4px;
  background: none;
  color: var(--ao-color-foreground);
  font: inherit;
  cursor: pointer;
}

.canvas-calculate button:hover:enabled {
  background: var(--ao-color-accent);
}

.canvas-calculate button:disabled {
  opacity: 0.6;
  cursor: default;
}

.canvas-calculate button:focus-visible {
  outline: 2px solid var(--ao-color-ring);
  outline-offset: 1px;
}

.canvas-body {
  position: relative;
  display: flex;
  flex-direction: column;
  flex: 1 1 0;
  min-height: 0;
}

/* The grid and the docked pivot field panel side by side: opening the panel narrows the grid
   (its ResizeObserver repaints the canvas) instead of covering its right edge. */
.canvas-dock {
  display: flex;
  flex: 1 1 0;
  min-height: 0;
}

.canvas-dock > .canvas-scroller {
  flex: 1 1 0;
  min-width: 0;
}

/* Cells are selected by dragging, never text (the editor opts back in). */
.canvas-scroller {
  user-select: none;
  -webkit-user-select: none;
  position: relative;
  overflow: auto;
  min-height: 0;
  outline: none;
  overscroll-behavior: contain;
}

/* Only a viewer's scroller keeps the focus itself. */
.canvas-scroller:focus-visible[role] {
  outline: 2px solid var(--ao-color-primary);
  outline-offset: -2px;
}

/* Own scrollbar tracks: a fixed 10px track, never an overlay over the last row or
   the sheet tabs below; the thumb is thin and grows under the pointer. */
.canvas-scroller::-webkit-scrollbar {
  width: 10px;
  height: 10px;
}

.canvas-scroller::-webkit-scrollbar-track,
.canvas-scroller::-webkit-scrollbar-corner {
  background: var(--ao-color-muted);
}

.canvas-scroller::-webkit-scrollbar-thumb {
  border: 3px solid transparent;
  border-radius: 5px;
  background: color-mix(in srgb, var(--ao-color-muted-foreground) 45%, transparent) padding-box;
}

.canvas-scroller::-webkit-scrollbar-thumb:hover {
  border-width: 1px;
  background-color: color-mix(in srgb, var(--ao-color-muted-foreground) 75%, transparent);
}

.canvas-spacer {
  position: relative;
}

/* `clip`, not `hidden`: the stage is no scroll container, so revealing the editor's caret
   can never scroll it. */
.canvas-stage {
  position: sticky;
  top: 0;
  left: 0;
  overflow: clip;
}

.canvas-paper {
  position: absolute;
  inset: 0;
  display: block;
}

.canvas-overlay {
  position: absolute;
  inset: 0;
  pointer-events: none;
}

.sel-active {
  outline: 2px solid var(--ao-color-primary);
  outline-offset: -2px;
  background-color: color-mix(in srgb, var(--ao-color-primary) 8%, transparent);
}

.sel-range {
  background-color: color-mix(in srgb, var(--ao-color-primary) 10%, transparent);
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--ao-color-primary) 50%, transparent);
}

.canvas-notice {
  position: absolute;
  top: 4px;
  right: 20px;
  z-index: 3;
  max-width: calc(100% - 40px);
  pointer-events: none;
  font-size: 12px;
  padding: 2px 10px;
  border-radius: 6px;
  border: 1px solid var(--ao-color-border);
  background: var(--ao-color-card);
  color: var(--ao-color-success);
}

/* It ends with a sheet's name, which may be long. */
.canvas-notice.one-line {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.notice-button {
  pointer-events: auto;
  cursor: pointer;
  margin-inline-start: 8px;
  text-decoration: underline;
  color: var(--ao-color-primary);
}

.canvas-notice.warn {
  color: var(--ao-color-warning);
}

.sel-active.read-only {
  outline-style: dashed;
  outline-color: var(--ao-color-muted-foreground);
}

/* Unseen, but laid out: hidden for real it could not have the focus. Text must be selectable in
   it, or WebKit does not take it for a text field. */
.canvas-cell-standby {
  position: absolute;
  box-sizing: border-box;
  margin: 0;
  padding: 0;
  border: 0;
  outline: none;
  resize: none;
  overflow: hidden;
  white-space: pre;
  user-select: text;
  -webkit-user-select: text;
}

/* Exactly over the cell, painted like it (font, colours, padding = CELL_PAD); the active
   cell's frame is drawn outside it, so nothing looks like a form field. */
.canvas-cell-editor {
  position: absolute;
  pointer-events: auto;
  box-sizing: border-box;
  margin: 0;
  padding: 1px 2px 0;
  border: 0;
  border-radius: 0;
  outline: none;
  box-shadow: 0 0 0 2px var(--ao-color-primary);
  resize: none;
  overflow: hidden;
  user-select: text;
  -webkit-user-select: text;
  z-index: 2;
}
</style>
