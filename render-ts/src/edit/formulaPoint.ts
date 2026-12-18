/**
 * Excel's point mode while a formula is edited, headless, for the cell editor and the formula
 * bar alike. Where a reference may go (after `=`, `(`, a separator or an operator), a click on a
 * cell inserts its reference, a drag a range (`A1:B3`), a click on another sheet's tab and then
 * a cell `'Sheet name'!A1`. Arrow keys in enter mode insert and move the reference (Shift
 * extends it); in edit mode arrows move the caret. Typing ends the point: an operator then
 * starts the next one. F4 cycles `$` on the reference at the caret. The add gesture (⌘+click on
 * a Mac, Ctrl+click elsewhere) or its drag right after a reference adds another one after a
 * separator (`=SUM(A1,C3,E5:F6`), on this sheet or another; a plain click replaces only the
 * last pointed one.
 *
 * Every reference of the draft gets its colour (`findRefs`): `colorRuns` for the editors'
 * coloured text, `refBoxes` for the coloured boxes on the grid of those on the shown sheet.
 *
 * The edit session survives a sheet switch only while a reference may be pointed at
 * (`keepsEditing`); the editor then hides on the other sheet (`isOffSheet`) and, once the
 * session ends there, the host returns to the edited cell's sheet. A switch that does not keep
 * the session (a value edit, or a formula not at an insert place) commits it and stays on the
 * clicked sheet, as in Excel.
 *
 * Framework-free: the state the host renders (`editSheet`) is plain data announced through
 * `onChange`; the pointed reference's span and corners are internal. The host owns the DOM: it
 * tells the model when the session or the draft changed (`editingChanged`, `draftChanged`),
 * sends pointer events on the grid (capture phase, ahead of the selection) and keys of the
 * editors, and supplies the caret of the focused field, its update, the scroll into view and the
 * return to the edited sheet as callbacks.
 */
import type { Box, CellRect, Hit, ViewState } from "../grid/geometry.js";
import type { CellEditor, CellEditorKey, EditorMode } from "./cellEditor.js";
import { EDIT_SESSION_ATTR } from "./cellEditor.js";
import { canInsertRef, cycleAbsolute, findRefs, REF_COLORS, refText, type FormulaRef } from "./formulaRefs.js";

/** The editor session a formula is typed in, as point mode and the function hints use it. */
export interface FormulaSession {
  /** The edited cell, null when no editor is open. */
  editing(): { row: number; col: number } | null;
  draft(): string;
  setDraft(draft: string): void;
  mode(): EditorMode;
  setMode(mode: EditorMode): void;
}

/** A `FormulaSession` over a headless `CellEditor`. */
export function formulaSessionOf(editor: Pick<CellEditor, "state" | "setDraft" | "setMode">): FormulaSession {
  return {
    editing: () => editor.state().editing,
    draft: () => editor.state().draft,
    setDraft: (d) => editor.setDraft(d),
    mode: () => editor.state().mode,
    setMode: (m) => editor.setMode(m),
  };
}

/** Whether an open editor holds a formula (its draft starts with `=`). */
export function isFormulaDraft(editing: boolean, draft: string): boolean {
  return editing && draft.startsWith("=");
}

/** One axis of the sheet, as point mode uses it (an `Axis` fits). */
export interface PointAxis {
  readonly count: number;
  step(i: number, steps: number): number;
}

/** The sheet's geometry, as point mode uses it (a `SheetGeometry` fits). */
export interface PointGeometry {
  readonly headerW: number;
  readonly headerH: number;
  readonly rows: PointAxis;
  readonly cols: PointAxis;
  /** The rectangle grown over the merges it touches. */
  expand(rect: CellRect): CellRect;
  hit(x: number, y: number, v: ViewState): Hit;
  boxes(rect: CellRect, v: ViewState): Box[];
}

/** A coloured box of a reference on the grid (view pixels). */
export type RefBox = Box & { color: string; key: string };

/** Whether the shown sheet is another one than the edited cell's while a session is open. */
export function isOffSheet(editing: boolean, editSheet: string | null, shown: string | undefined): boolean {
  return editing && editSheet !== null && editSheet !== shown;
}

/**
 * The coloured boxes of the references on the shown sheet: a reference without a sheet is on
 * `home` (the edited cell's sheet); sheet names compare case-insensitively. Rectangles are
 * clipped to the sheet; one reference may give several boxes (frozen panes).
 */
export function refBoxes(geo: PointGeometry | null, view: ViewState, refs: readonly FormulaRef[], shown: string | undefined, home: string | null): RefBox[] {
  if (!geo || !refs.length) return [];
  const on = (shown ?? "").toLowerCase();
  const homeSheet = (home ?? "").toLowerCase();
  const out: RefBox[] = [];
  refs.forEach((r, i) => {
    if ((r.sheet === null ? homeSheet : r.sheet.toLowerCase()) !== on) return;
    const rect = { ...r.rect, lastRow: Math.min(r.rect.lastRow, geo.rows.count - 1), lastCol: Math.min(r.rect.lastCol, geo.cols.count - 1) };
    if (rect.firstRow > rect.lastRow || rect.firstCol > rect.lastCol) return;
    geo.boxes(rect, view).forEach((b, k) => out.push({ ...b, color: REF_COLORS[r.color], key: `${i}:${k}` }));
  });
  return out;
}

/** The argument separator: `;` when the draft already separates with it, else `,`. */
export function argSeparator(draft: string): string {
  return draft.includes(";") && !draft.includes(",") ? ";" : ",";
}

/** The parts of a pointer event point mode reads (a DOM `PointerEvent` fits). */
export interface PointPointer {
  button: number;
  clientX: number;
  clientY: number;
  shiftKey?: boolean;
  ctrlKey?: boolean;
  metaKey?: boolean;
  /** The element pressed: a press inside the session's views (`data-edit-session`) is theirs. */
  target?: unknown;
  preventDefault(): void;
  stopPropagation(): void;
}

/** Point mode's state; a new object after every change. */
export interface FormulaPointState {
  /** The sheet the edited cell is on (the session may visit another one); null without a session. */
  readonly editSheet: string | null;
}

export interface FormulaPointOptions {
  session: FormulaSession;
  geometry: () => PointGeometry | null;
  view: () => ViewState;
  /** The sheet shown. */
  sheetName: () => string | undefined;
  sheetNames: () => string[];
  /** Whether the host runs on a Mac: the add gesture is ⌘+click there, Ctrl+click elsewhere. */
  mac: boolean;
  /**
   * The caret (selection start) of the session's focused field, or of `target` when it is one
   * of the session's text fields (a key's target); null when there is none (the draft's end is
   * used).
   */
  caret: (target?: unknown) => number | null;
  /** Puts the caret (or a selection) in the session's focused field once the draft is shown. */
  setCaret: (start: number, end: number) => void;
  /** Gives the session's field the focus back (a sheet tab was clicked without taking it). */
  focusField: () => void;
  /** Scrolls the cell into view. */
  reveal: (row: number, col: number) => void;
  /** Event point → view point of the grid. */
  pointAt: (e: { clientX: number; clientY: number }) => { x: number; y: number };
  /**
   * A kept session (one that pointed at another sheet) ended there: show sheet `index` (the
   * edited cell's) and then select `cell` on it. Not called when the session ended because a
   * sheet switch did not keep it: the clicked sheet stays shown.
   */
  returnTo: (index: number, cell: { row: number; col: number }) => void;
}

export interface FormulaPoint {
  state(): FormulaPointState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: FormulaPointState) => void): () => void;
  /** The session opened or closed (`old`: the edited cell before). */
  editingChanged(editing: { row: number; col: number } | null, old: { row: number; col: number } | null | undefined): void;
  /** The draft changed (after the change is applied): typing ends the pointed reference. */
  draftChanged(draft: string): void;
  /** The draft's references (none when it is no formula). */
  refs(): FormulaRef[];
  /** Whether the shown sheet is not the edited cell's. */
  offSheet(): boolean;
  /** Whether a click or an arrow now points at a cell. */
  pointing(): boolean;
  /** Whether the caret sits right after a reference (pointed or typed): the add gesture adds one. */
  afterRef(): boolean;
  /**
   * A pointer press on the grid (capture phase). True when it started pointing: the event is
   * consumed and the host forwards `pointerMove`/`pointerUp` until the button is released.
   */
  pointerDown(e: PointPointer): boolean;
  /** A move while pointing: a drag makes a range. */
  pointerMove(e: { clientX: number; clientY: number }): void;
  /** The button was released: the drag ends. */
  pointerUp(): void;
  /** Whether a drag is in progress. */
  dragging(): boolean;
  /** A key in the cell editor or the formula bar; true when point mode used it. */
  onKey(e: CellEditorKey): boolean;
  /**
   * The shown sheet changes while editing: true keeps the session (a reference may be pointed
   * at on the other sheet, or it returns to the edited sheet). False: the host commits the
   * session, and its end does not return to the edited sheet (the clicked sheet stays shown).
   */
  keepsEditing(): boolean;
}

const ARROWS: Record<string, [number, number]> = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] };

type Cell = { row: number; col: number };

export function createFormulaPoint(o: FormulaPointOptions): FormulaPoint {
  const ed = o.session;
  let s: FormulaPointState = { editSheet: null };
  const listeners = new Set<(s: FormulaPointState) => void>();
  function set(patch: Partial<FormulaPointState>) {
    s = { ...s, ...patch };
    for (const fn of [...listeners]) fn(s);
  }

  /** The pointed reference's span in the draft, and its corners. */
  let span: { start: number; end: number } | null = null;
  let anchor: Cell = { row: 0, col: 0 };
  let active: Cell = { row: 0, col: 0 };
  /** The draft point mode wrote last: a change to anything else ends the pointed reference. */
  let written: string | null = null;
  let dragging = false;
  /** A sheet switch did not keep the session: its end stays on the shown sheet. */
  let left = false;

  const formula = () => isFormulaDraft(!!ed.editing(), ed.draft());
  const refs = () => (formula() ? findRefs(ed.draft()) : []);
  const offSheet = () => isOffSheet(!!ed.editing(), s.editSheet, o.sheetName());

  function editingChanged(e: Cell | null, old: Cell | null | undefined) {
    if (e && !old) {
      left = false;
      set({ editSheet: o.sheetName() ?? null });
    }
    if (!e) {
      span = null;
      const back = s.editSheet;
      const stay = left;
      left = false;
      set({ editSheet: null });
      // A kept session committed or cancelled on another sheet: back to the edited cell. One
      // the switch ended stays on the clicked sheet, as in Excel.
      if (!stay && old && back !== null && back !== o.sheetName()) {
        const i = o.sheetNames().indexOf(back);
        if (i >= 0) o.returnTo(i, { row: old.row, col: old.col });
      }
    }
  }

  function draftChanged(d: string) {
    if (d !== written) span = null;
  }

  function caret(target?: unknown): number {
    return o.caret(target) ?? ed.draft().length;
  }

  function pointing(): boolean {
    if (!formula()) return false;
    const c = caret();
    if (span && c === span.end) return true;
    return canInsertRef(ed.draft(), c);
  }

  function afterRef(): boolean {
    if (!formula()) return false;
    const c = caret();
    return (!!span && c === span.end) || refs().some((r) => r.end === c);
  }

  /** Inserts a separator at the caret and starts a new pointed reference after it. */
  function addSeparator() {
    const d = ed.draft();
    const at = caret();
    const sep = argSeparator(d);
    span = { start: at + sep.length, end: at + sep.length };
    written = d.slice(0, at) + sep + d.slice(at);
    ed.setDraft(written);
  }

  function rectOf(a: Cell, b: Cell): CellRect {
    const r = { firstRow: Math.min(a.row, b.row), lastRow: Math.max(a.row, b.row), firstCol: Math.min(a.col, b.col), lastCol: Math.max(a.col, b.col) };
    return o.geometry()?.expand(r) ?? r;
  }

  /** Writes the pointed reference (replacing the previous one of this point). */
  function place() {
    const shown = o.sheetName() ?? null;
    const text = refText(rectOf(anchor, active), offSheet() ? shown : null);
    const d = ed.draft();
    const at = span ?? { start: caret(), end: caret() };
    const next = d.slice(0, at.start) + text + d.slice(at.end);
    span = { start: at.start, end: at.start + text.length };
    written = next;
    ed.setDraft(next);
    o.setCaret(span.end, span.end);
  }

  function pointerDown(e: PointPointer): boolean {
    const add = !!(o.mac ? e.metaKey : e.ctrlKey) && afterRef();
    if (e.button !== 0 || !(add || pointing())) return false;
    const t = e.target as { closest?: (selector: string) => unknown } | null | undefined;
    if (t && typeof t.closest === "function" && t.closest(`[${EDIT_SESSION_ATTR}]`)) return false;
    const geo = o.geometry();
    if (!geo) return false;
    const { x, y } = o.pointAt(e);
    const hit = geo.hit(x, y, o.view());
    if (hit.area !== "cell") return false;
    e.preventDefault();
    e.stopPropagation();
    const at = { row: hit.row, col: hit.col };
    if (add) {
      addSeparator();
      anchor = at;
    } else if (!(e.shiftKey && span)) anchor = at;
    active = at;
    ed.setMode("enter");
    place();
    dragging = true;
    return true;
  }

  function pointerMove(e: { clientX: number; clientY: number }) {
    const geo = o.geometry();
    if (!dragging || !geo) return;
    const { x, y } = o.pointAt(e);
    const v = o.view();
    // Past the grid's edges the nearest cell is pointed at.
    const hit = geo.hit(Math.max(geo.headerW, Math.min(x, v.width - 1)), Math.max(geo.headerH, Math.min(y, v.height - 1)), v);
    if (hit.area !== "cell" || (hit.row === active.row && hit.col === active.col)) return;
    active = { row: hit.row, col: hit.col };
    place();
  }

  function pointerUp() {
    dragging = false;
  }

  function onKey(e: CellEditorKey): boolean {
    if (!formula() || e.isComposing || e.keyCode === 229) return false;
    if (e.key === "F4" && !e.metaKey && !e.ctrlKey && !e.altKey) {
      const out = cycleAbsolute(ed.draft(), caret(e.target));
      if (!out) return false;
      e.preventDefault();
      span = null;
      ed.setDraft(out.draft);
      o.setCaret(out.start, out.end);
      return true;
    }
    const arrow = ARROWS[e.key];
    if (!arrow || e.metaKey || e.ctrlKey || e.altKey || ed.mode() !== "enter" || offSheet()) return false;
    if (!pointing()) return false;
    e.preventDefault();
    const geo = o.geometry();
    const cell = ed.editing()!;
    if (!span) anchor = active = { row: cell.row, col: cell.col };
    const from = active;
    const step = (axis: "rows" | "cols", i: number, d: number) => (geo ? geo[axis].step(i, d) : Math.max(0, i + d));
    const next = { row: arrow[0] ? step("rows", from.row, arrow[0]) : from.row, col: arrow[1] ? step("cols", from.col, arrow[1]) : from.col };
    active = next;
    if (!e.shiftKey) anchor = next;
    o.reveal(next.row, next.col);
    place();
    return true;
  }

  function keepsEditing(): boolean {
    if (!ed.editing()) return false;
    left = false;
    if (s.editSheet !== null && s.editSheet === o.sheetName()) return true;
    if (!pointing()) {
      left = true;
      return false;
    }
    span = null;
    o.focusField();
    return true;
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    editingChanged,
    draftChanged,
    refs,
    offSheet,
    pointing,
    afterRef,
    pointerDown,
    pointerMove,
    pointerUp,
    dragging: () => dragging,
    onKey,
    keepsEditing,
  };
}
