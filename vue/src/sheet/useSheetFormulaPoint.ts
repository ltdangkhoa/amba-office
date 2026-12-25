/**
 * Excel's point mode while a formula is edited, in the cell editor or the formula
 * bar. Where a reference may go (after `=`, `(`, a separator or an operator), a click on a cell
 * inserts its reference, a drag a range (`A1:B3`), a click on another sheet's tab and then a
 * cell `'Sheet name'!A1`. Arrow keys in enter mode insert and move the reference (Shift
 * extends it); F2 switches to edit mode, where arrows move the caret. Typing ends the point:
 * an operator then starts the next one. F4 cycles `$` on the reference at the caret.
 * ⌘+click (Ctrl+click off a Mac) or ⌘+drag right after a reference adds another one after a
 * separator (`=SUM(A1,C3,E5:F6`), on this sheet or another; a plain click replaces only the
 * last pointed one).
 *
 * Every reference of the draft gets its colour (`findRefs`): the coloured text runs for the
 * editors and the coloured boxes on the grid for those on the shown sheet.
 *
 * The edit session survives a sheet switch only while a reference may be pointed at; the
 * editor then hides on the other sheet and the commit returns to the edited cell's sheet.
 *
 * The rules live in amba-office-render's headless `createFormulaPoint`; this composable keeps
 * the DOM side (the focused textarea's caret, the pointer listeners, `nextTick`), mirrors the
 * model's state into Vue refs and derives the coloured runs, boxes and the editor's look.
 */
import { computed, nextTick, onBeforeUnmount, shallowRef, watch, type CSSProperties, type Ref, type ShallowRef } from "vue";
import { colorRuns, createFormulaPoint, EDIT_SESSION_ATTR, findRefs, isFormulaDraft, isOffSheet, refBoxes, type RefBox } from "amba-office-render";
import type { SheetGeometry, ViewState } from "amba-office-render";
import type { SheetEditor } from "./useSheetEditor";

export interface SheetFormulaPointOptions {
  editor: SheetEditor;
  geometry: ShallowRef<SheetGeometry | null>;
  view: Ref<ViewState>;
  scroller: Ref<HTMLElement | null>;
  /** The cell editor's textarea. */
  input: Ref<HTMLTextAreaElement | null>;
  sheetName: () => string | undefined;
  sheetNames: () => string[];
  activeSheetIndex: Ref<number>;
  /** Selects a cell of the shown sheet (after returning from another sheet). */
  select: (row: number, col: number) => void;
  reveal: (row: number, col: number) => void;
  pointAt: (e: { clientX: number; clientY: number }) => { x: number; y: number };
  /** On a Mac ⌘ adds a reference, elsewhere Ctrl. */
  mac: boolean;
}

export function useSheetFormulaPoint(o: SheetFormulaPointOptions) {
  /** The focused textarea of the session (cell editor or formula bar). */
  function field(): HTMLTextAreaElement | null {
    const a = typeof document !== "undefined" ? document.activeElement : null;
    if (a instanceof HTMLTextAreaElement && a.closest(`[${EDIT_SESSION_ATTR}]`)) return a;
    return o.input.value;
  }

  const model = createFormulaPoint({
    session: {
      editing: () => o.editor.editing.value,
      draft: () => o.editor.draft.value,
      setDraft: (d) => (o.editor.draft.value = d),
      mode: () => o.editor.mode.value,
      setMode: (m) => (o.editor.mode.value = m),
    },
    geometry: () => o.geometry.value,
    view: () => o.view.value,
    sheetName: o.sheetName,
    sheetNames: o.sheetNames,
    mac: o.mac,
    caret: (target) => {
      const el = target instanceof HTMLTextAreaElement ? target : field();
      return el && typeof el.selectionStart === "number" ? el.selectionStart : null;
    },
    setCaret: (start, end) => {
      void nextTick(() => {
        const el = field();
        el?.setSelectionRange?.(start, end);
      });
    },
    // The session's field keeps the focus (the tab was clicked without taking it).
    focusField: () => void nextTick(() => field()?.focus({ preventScroll: true })),
    reveal: o.reveal,
    pointAt: o.pointAt,
    returnTo: (i, cell) => {
      o.activeSheetIndex.value = i;
      void nextTick(() => o.select(cell.row, cell.col));
    },
  });
  // The model's state, mirrored: a new object after every change.
  const state = shallowRef(model.state());
  model.onChange((s) => (state.value = s));
  /** The sheet the edited cell is on (the session may visit another one). */
  const editSheet = computed(() => state.value.editSheet);

  const formula = computed(() => isFormulaDraft(!!o.editor.editing.value, o.editor.draft.value));
  const refs = computed(() => (formula.value ? findRefs(o.editor.draft.value) : []));
  const runs = computed(() => (refs.value.length ? colorRuns(o.editor.draft.value, refs.value) : null));
  const offSheet = computed(() => isOffSheet(!!o.editor.editing.value, editSheet.value, o.sheetName()));

  watch(
    () => o.editor.editing.value,
    (e, old) => model.editingChanged(e, old),
  );
  // Typing (or any change not made here) ends the pointed reference.
  watch(
    () => o.editor.draft.value,
    (d) => model.draftChanged(d),
  );

  // ─── Pointer (capture, ahead of the grid's selection) ───
  function onDown(e: PointerEvent) {
    if (!model.pointerDown(e)) return;
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  }
  function onMove(e: PointerEvent) {
    model.pointerMove(e);
  }
  function onUp() {
    model.pointerUp();
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
  }

  /** A key in the cell editor or the formula bar; true when point mode used it. */
  const onKey = (e: KeyboardEvent): boolean => model.onKey(e);
  /**
   * The shown sheet changes while editing: true keeps the session (a reference may be pointed
   * at on the other sheet, or it returns to the edited sheet).
   */
  const keepsEditing = (): boolean => model.keepsEditing();
  /** Whether a click or an arrow now points at a cell. */
  const pointing = (): boolean => model.pointing();

  // ─── Coloured boxes of the references on the shown sheet ───
  const boxes = computed<RefBox[]>(() => refBoxes(o.geometry.value, o.view.value, refs.value, o.sheetName(), editSheet.value));

  // ─── The cell editor's look ───
  /** Hidden on another sheet; over a coloured mirror (transparent text) for a formula with references. */
  function editorStyle(s: CSSProperties): CSSProperties {
    if (offSheet.value) return { ...s, clipPath: "inset(50%)", pointerEvents: "none" };
    return runs.value ? { ...s, color: "transparent", background: "transparent", caretColor: s.color } : s;
  }
  function mirrorOf(layout: { style: CSSProperties; hidden: boolean } | null) {
    return runs.value && layout && !layout.hidden && !offSheet.value ? { style: layout.style, runs: runs.value } : null;
  }

  let attached: HTMLElement | null = null;
  function attach(el: HTMLElement | null) {
    attached?.removeEventListener("pointerdown", onDown, true);
    attached = el;
    el?.addEventListener("pointerdown", onDown, true);
  }
  watch(o.scroller, attach, { immediate: true });
  onBeforeUnmount(() => {
    attach(null);
    onUp();
  });

  return { refs, runs, boxes, offSheet, editSheet, onKey, keepsEditing, pointing, editorStyle, mirrorOf };
}
