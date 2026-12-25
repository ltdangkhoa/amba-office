/**
 * The cell editor's element in the canvas grid: its box (the active cell or its merge, grown like
 * Excel by `editorRect`), its font and colours, focus, live sizing while an IME composes, and the
 * scroll lock that keeps caret keys from scrolling the grid.
 *
 * The element is always mounted. While no cell is edited it stands by: empty, unseen, on the active
 * cell, and it has the focus whenever the grid has it. An input method works only in a text
 * field, and its composition ends when the field is made or swapped under it; so the first letter
 * goes to this field, and the text that arrives opens the editor around it (`onInput`). Nothing is
 * written to the field while it composes; what must change it ends the composition first.
 *
 * Sizing: the textarea measures itself (`EditorDom`): its one-line `scrollWidth` decides when
 * the editor reaches the visible edge, and its wrapped `scrollHeight` gives the height, so the
 * editor wraps in WebKit whatever its text metrics. A hidden span in the editor's font is the
 * floor for the width (and all there is where the DOM lays out nothing).
 *
 * Scrolling: the edit session survives the wheel. The editor sits on its cell, not
 * on the cell's visible part, and moves with it; scrolled out of view it is clipped away but
 * stays mounted and focused (draft, caret, mode, IME kept). A key typed then scrolls the cell
 * back first, as in Excel.
 *
 * The box, the look, the style, the measuring styles, the "scroll back before a key" rule and
 * the scroll lock live in amba-office-render (`editorCellOf`, `editorLookOf`, `editorLayoutOf`,
 * `editorDom`, `editorStandbyStyle`, `revealsEditorBeforeKey`, `createEditorScrollLock`); this composable keeps the
 * element, the hidden span, focus, the watchers and the DOM reads and writes.
 */
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch, type CSSProperties, type Ref, type ShallowRef } from "vue";
import type { CellRef, GridBox as Box, GridContext as Ctx2D, SheetGeometry, ViewState } from "amba-office-render";
import {
  createEditorScrollLock,
  editorCellOf,
  editorDom,
  editorLayoutOf,
  editorLookOf,
  editorMeasurer,
  editorRectOf,
  editorStandbyStyle,
  goesOn,
  isSecondaryPress,
  revealsEditorBeforeKey,
  standbyIgnores,
  standbyKey,
  type EditorDom,
  type EditorMeasureStyle,
  type EditorRect,
  type EditorTextMetrics,
  type Measurer,
} from "amba-office-render";
import type { SheetEditor } from "./useSheetEditor";

/** Runs `read` with `style` on the element for the time of one forced layout, then puts it back. */
function measuring(el: HTMLElement, style: EditorMeasureStyle, read: () => number): number {
  const saved = el.style.cssText;
  Object.assign(el.style, style);
  try {
    return read() || 0;
  } finally {
    el.style.cssText = saved;
  }
}

function domOf(el: HTMLTextAreaElement, box: Box): EditorDom {
  return editorDom(box.height, (style, read) => measuring(el, style, () => el[read]));
}

export function useSheetEditorView(o: {
  editor: SheetEditor;
  geometry: ShallowRef<SheetGeometry | null>;
  view: Ref<ViewState>;
  cellAt: (row: number, col: number) => CellRef | null;
  scroller: Ref<HTMLElement | null>;
  /** The active cell: the field waits there. */
  active: () => { row: number; col: number };
  /** Text came for a cell that cannot be edited now. */
  refused?: () => void;
  /** Scrolls the cell fully into view. */
  reveal?: (row: number, col: number) => void;
  /** Tests: a canvas context to measure with (jsdom lays out nothing). */
  testContext?: (canvas: HTMLCanvasElement) => Ctx2D | null;
}) {
  const input = ref<HTMLTextAreaElement | null>(null);
  const editing = o.editor.editing;
  /** The scroll position caret keys must not change (see "Scroll lock"). */
  const lock = createEditorScrollLock();

  // ─── Measuring ───
  let measure: Measurer | null = null;
  let span: HTMLSpanElement | null = null;
  function domContext(): EditorTextMetrics | null {
    if (typeof document === "undefined" || !document.body) return null;
    const s = document.createElement("span");
    s.setAttribute("aria-hidden", "true");
    s.style.cssText = "position:absolute;left:-100000px;top:0;visibility:hidden;white-space:pre;pointer-events:none;";
    document.body.appendChild(s);
    span = s;
    return {
      font: "",
      measureText(t: string) {
        s.style.font = this.font;
        s.textContent = t;
        return { width: s.getBoundingClientRect().width };
      },
    };
  }
  function measurer(): Measurer {
    if (measure) return measure;
    let ctx: EditorTextMetrics | null = null;
    if (o.testContext) {
      const c = o.testContext(document.createElement("canvas"));
      if (c && "measureText" in c) ctx = c as unknown as EditorTextMetrics;
    } else ctx = domContext();
    measure = editorMeasurer(ctx);
    return measure;
  }
  onBeforeUnmount(() => span?.remove());

  // ─── Box and style ───
  /** The cell (or merge) in view coordinates, unclipped, and the pane it shows in. */
  const cell = computed(() => {
    const geo = o.geometry.value;
    const e = editing.value;
    if (!geo || !e) return null;
    return editorCellOf(geo, o.view.value, e);
  });

  /** Font, colours and alignment of the cell being edited. */
  const look = computed(() => {
    const e = editing.value;
    if (!e) return null;
    return editorLookOf(o.cellAt(e.row, e.col)?.style);
  });

  function rectOf(dom?: EditorDom): EditorRect | null {
    const c = cell.value;
    const l = look.value;
    if (!c || !l) return null;
    return editorRectOf(c, l, o.editor.draft.value, measurer(), dom);
  }

  /** The rect the textarea measured for itself (`fit`); until it has, the measurer's estimate. */
  const fitted = shallowRef<EditorRect | null>(null);
  const estimate = computed(() => rectOf());

  // ─── The text of the field ───
  /** An input method is composing in the field. */
  let composing = false;
  /** The composition is being ended from here: its last events belong to no cell. */
  let ending = false;
  /**
   * Text around the caret that belongs to a cell whose check was left without a key (an input
   * method, dictation): the field cannot be emptied then without ending what is being typed, so
   * the next cell's text is read from between.
   */
  let carried: { before: string; after: string } | null = null;
  /** What the field holds for the cell it is on. */
  const textOf = (el: HTMLTextAreaElement) => (carried ? el.value.slice(carried.before.length, el.value.length - carried.after.length) : el.value);
  const focused = () => !!input.value && document.activeElement === input.value;

  /** Ends the composition as leaving the field does, and comes back. */
  function endComposition(el: HTMLTextAreaElement) {
    const had = focused();
    ending = true;
    el.blur();
    composing = ending = false;
    if (had) el.focus({ preventScroll: true });
  }

  /** The field shows the draft, or nothing while no cell is edited. */
  function write() {
    const el = input.value;
    const text = editing.value ? o.editor.draft.value : "";
    if (!el || el.value === text) return;
    // Waits for the text that is coming in.
    if (carried && textOf(el) === text) return;
    carried = null;
    if (composing) endComposition(el);
    el.value = text;
  }

  /** Measures the mounted textarea (after Vue patched it) for the current text and cell. */
  function fit() {
    const el = input.value;
    const c = cell.value;
    fitted.value = el && c ? rectOf(domOf(el, c.box)) : null;
    if (el && fitted.value && !fitted.value.scrolls) el.scrollTop = 0;
  }
  watch(
    () => [editing.value, o.editor.draft.value, cell.value, look.value, input.value],
    () => {
      write();
      fit();
    },
    { flush: "post" },
  );

  const layout = computed(() => {
    const c = cell.value;
    const l = look.value;
    const rect = fitted.value ?? estimate.value;
    if (!c || !l || !rect) return null;
    const { style, hidden, clipped } = editorLayoutOf(c, l, rect);
    const css: CSSProperties = { ...style };
    return { rect, style: css, hidden, clipped };
  });
  const multiline = () => !!layout.value?.rect.wrapped;

  /** The field's place while no cell is edited. */
  const standby = computed<CSSProperties>(() => {
    const geo = o.geometry.value;
    return { ...editorStandbyStyle(geo && editorCellOf(geo, o.view.value, o.active())) };
  });

  watch(editing, async (e) => {
    // Opened by the text typed into the field: focus and caret are right, and the input method may be at work.
    const typed = !!e && focused() && textOf(input.value!) === o.editor.draft.value;
    if (!typed) lock.release();
    fitted.value = null;
    // Opened from the formula bar: the bar keeps the focus.
    if (!e || typed || o.editor.origin.value === "bar") return;
    await nextTick();
    if (editing.value !== e) return;
    const el = input.value;
    el?.focus({ preventScroll: true });
    el?.setSelectionRange?.(el.value.length, el.value.length);
  });

  /**
   * Every input, composing ones too (unlike `v-model`), so the editor grows while an IME composes.
   * Text in the waiting field opens the editor with it. Not at `compositionstart`: a composition
   * given up before its first letter would leave an empty editor, which clears the cell on leaving.
   */
  function onInput(e: Event) {
    const el = e.target as HTMLTextAreaElement;
    if (ending) return;
    const text = textOf(el);
    if (!composing) settle(el, text);
    if (editing.value) {
      o.editor.draft.value = text;
      return;
    }
    const typed = !!text && !standbyIgnores((e as InputEvent).inputType);
    if (typed && o.editor.open(text)) return;
    if (typed) o.refused?.();
    // Refused while composing: the next letter tries again with the whole text.
    if (!composing) el.value = "";
  }

  /** Drops the text of the cell that was left. */
  function settle(el: HTMLTextAreaElement, text: string) {
    if (!carried) return;
    carried = null;
    el.value = text;
  }

  /** Text comes for a cell while the one before is still being checked: it is the next cell's. */
  function handOver() {
    const el = input.value;
    if (!el || !o.editor.checking.value) return;
    carried = { before: el.value.slice(0, el.selectionStart), after: el.value.slice(el.selectionEnd) };
    if (!o.editor.leaveCheck()) carried = null;
  }

  /** The waiting field takes text only. */
  function onBeforeInput(e: Event) {
    if (/^insert/.test((e as InputEvent).inputType ?? "")) handOver();
    if (!editing.value && standbyIgnores((e as InputEvent).inputType)) e.preventDefault();
  }

  function onCompositionStart() {
    handOver();
    composing = true;
  }

  function onCompositionEnd(e: Event) {
    composing = false;
    if (ending) return;
    const el = e.target as HTMLTextAreaElement;
    settle(el, textOf(el));
    if (!editing.value) el.value = "";
    else if (o.editor.draft.value !== el.value) o.editor.draft.value = el.value;
  }

  // ─── Focus ───
  /** The grid has the focus: the field takes it. */
  const focusField = () => input.value?.focus({ preventScroll: true });

  function onBlur(e: FocusEvent) {
    if (ending) return;
    composing = false;
    if (input.value) settle(input.value, textOf(input.value));
    if (editing.value) o.editor.onEditorBlur(e);
    else if (input.value) input.value.value = "";
  }

  // ─── Scroll lock ───
  // A caret key the browser cannot use, and any key while an IME composes (left alone), falls
  // through to scrolling the grid's scroller in WebKit. While the editor is open such a scroll
  // is put back; the wheel and the scrollbars always scroll (they release the lock).
  // While no cell is edited the key goes on to the grid (`useSheetKeys`).
  function onKeyDown(e: KeyboardEvent) {
    // The text of the open cell is still being checked: this key is the next cell's, and the field
    // is emptied before the key's own text arrives.
    if (o.editor.checking.value && goesOn(e) && o.editor.leaveCheck()) write();
    const el = o.scroller.value;
    const ed = editing.value;
    if (!ed) {
      // The letter that opens the editor scrolls nothing either.
      if (el && standbyKey(e) !== "key") {
        lock.keyDown({ key: e.key, isComposing: true, keyCode: 229 }, { left: el.scrollLeft, top: el.scrollTop });
        lock.keyHandled();
      }
      return;
    }
    e.stopPropagation();
    // Typing into an editor scrolled (partly) out of view brings its cell back first.
    if (revealsEditorBeforeKey(e.key, !!layout.value?.clipped)) {
      o.reveal?.(ed.row, ed.col);
      if (el) lock.moved({ left: el.scrollLeft, top: el.scrollTop });
    }
    if (el) lock.keyDown(e, { left: el.scrollLeft, top: el.scrollTop });
    o.editor.handleEditorKey(e);
    lock.keyHandled();
  }

  function onKeyUp(e: KeyboardEvent) {
    if (editing.value) e.stopPropagation();
    lock.keyUp();
  }

  /** The wheel or a scrollbar: the owner scrolls, nothing is put back. */
  function release() {
    lock.release();
  }

  /** The grid's scroller scrolled: put back when a caret key did it while the editor is open. */
  function onScroll() {
    const el = o.scroller.value;
    if (!el) return;
    const back = lock.scrolled(!!editing.value);
    if (!back) return;
    if (el.scrollLeft !== back.left) el.scrollLeft = back.left;
    if (el.scrollTop !== back.top) el.scrollTop = back.top;
  }

  // ─── Right-click ───
  // WebKit on macOS selects the word under a secondary click before it fires `contextmenu`
  // (and before the page can prevent it). The caret or selection from just before the press is
  // kept and put back in `contextmenu`, so the native text menu acts on what the owner had.
  let kept: { start: number; end: number; dir: "forward" | "backward" | "none" } | null = null;

  function onPointerDown(e: PointerEvent) {
    o.editor.onEditorPointer();
    const el = input.value;
    kept = el && isSecondaryPress(e) ? { start: el.selectionStart, end: el.selectionEnd, dir: el.selectionDirection ?? "none" } : null;
  }

  /** Native menu stays; only the selection WebKit changed is put back. The waiting field leaves it to the grid. */
  function onContextMenu(e: Event) {
    if (!editing.value) return;
    e.stopPropagation();
    const el = input.value;
    if (el && kept && (el.selectionStart !== kept.start || el.selectionEnd !== kept.end)) {
      el.setSelectionRange(kept.start, kept.end, kept.dir);
    }
    kept = null;
  }

  return { input, layout, standby, multiline, focusField, onBlur, onInput, onBeforeInput, onCompositionStart, onCompositionEnd, onKeyDown, onKeyUp, onScroll, release, onPointerDown, onContextMenu };
}
