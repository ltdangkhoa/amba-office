/**
 * The headless cell editor session of a grid: opening an editor on the active cell, its draft,
 * Excel's two editor modes, the keys inside it and on the grid, and the commit that writes the
 * typed input through an `EditHistory` and records an undo step. Framework-free: the state is
 * plain data replaced on every change and announced through `onChange`, so a host can mirror it
 * into its own store; focus, the selection move, validation and the optimistic preview go
 * through callbacks. The host renders the editor (an input over the cell, a formula bar) and
 * sends its keys here.
 *
 * Excel's two editor modes: **enter** (started by typing) — arrow keys commit and move the
 * active cell one step; **edit** (F2, double-click, a click inside the editor) — Left/Right move
 * the caret, Home/End go to the line's ends, Up/Down move between lines and never leave the
 * cell. F2 toggles between them. Enter/Tab commit and move (Shift: the other way), Esc cancels,
 * Alt+Enter and Ctrl+Enter (not Cmd) insert a line break. Nothing is done while an IME composes.
 *
 * A commit writes nothing when the input did not change; open parentheses of a formula are
 * closed first. A host validation may refuse the value: the editor then stays open on the typed
 * text. The undo step reverts the edit's revision (the file exactly as it was) when the write
 * made one, else writes the previous input back (with the number format a typed date replaced).
 */
import type { CellRef } from "../grid/cellSource.js";
import { caretAction, CARET_KEYS } from "./editorCaret.js";
import { inputOf } from "./cellInput.js";
import { closeFormula } from "./formulaRefs.js";
import type { EditHistory, EditPreview, EditStep, PendingCell } from "./editHistory.js";

/** Where a commit moves the active cell afterwards (null: it stays). */
export type EditMove = "down" | "up" | "right" | "left" | null;
/** `enter`: started by typing, arrows commit. `edit`: arrows move the caret in the cell. */
export type EditorMode = "enter" | "edit";
/** Where the session was opened: the formula bar keeps the focus, the cell editor takes it. */
export type EditorOrigin = "cell" | "bar";

/** The cell being edited. `sheet`: the edited cell's, kept while a formula points at another sheet. */
export interface EditingCell {
  row: number;
  col: number;
  /** The cell's input when the editor opened: a commit of the same text writes nothing. */
  original: string;
  sheet?: string;
}

/** The session's state; a new object after every change. */
export interface CellEditorState {
  readonly editing: EditingCell | null;
  readonly draft: string;
  readonly mode: EditorMode;
  readonly origin: EditorOrigin;
  /** A host validation is pending: a second commit of the same session (blur after Enter) is dropped. */
  readonly checking: boolean;
}

/** The text field a key came from (a textarea or an input): caret keys and line breaks act on it. */
export interface EditorTextField {
  value: string;
  selectionStart: number | null;
  selectionEnd: number | null;
  selectionDirection?: "forward" | "backward" | "none" | null;
  setSelectionRange(start: number, end: number, direction?: "forward" | "backward" | "none"): void;
  setRangeText(text: string, start: number, end: number, mode?: "select" | "start" | "end" | "preserve"): void;
}

/** The parts of a key event the session reads (a DOM `KeyboardEvent` fits). */
export interface CellEditorKey {
  key: string;
  shiftKey?: boolean;
  ctrlKey?: boolean;
  metaKey?: boolean;
  altKey?: boolean;
  isComposing?: boolean;
  keyCode?: number;
  /** The editor's text field for keys inside the editor. */
  target?: unknown;
  preventDefault(): void;
  stopPropagation?(): void;
}

/** The attribute that marks the session's views (cell editor, formula bar): focus moving between them keeps it open. */
export const EDIT_SESSION_ATTR = "data-edit-session";

export interface CellEditorOptions<K extends CellEditorKey = CellEditorKey> {
  /** The history writes go through and steps are recorded in. */
  history: EditHistory;
  /** The sheet shown. */
  sheetName: () => string | undefined;
  /** The active cell. */
  active: () => { row: number; col: number };
  /** A cell's data (the editor opens on its input, `inputOf`). */
  cellAt: (row: number, col: number) => CellRef | null;
  /** Whether this file can be edited at all (a writable workbook, not locked). */
  editable: () => boolean;
  /** Read-only for now (default: `history.readOnly()`): no editor opens. */
  readOnly?: () => boolean;
  /** Moves the selection after a commit (only when the edited sheet is shown). */
  move: (dr: number, dc: number) => void;
  focusGrid: () => void;
  /** Whether the editor shows several lines (wrapped or with breaks): Up/Down move in it. */
  multiline?: () => boolean;
  /** Paints the previous values while an undo of a commit reverts its revision. */
  preview?: (cells: PendingCell[]) => EditPreview;
  /** A cell a commit, or its undo or redo, wrote. */
  onEdited?: (e: { sheet: string; row: number; col: number; value: string }) => void;
  /**
   * Whether a typed value may be written into the cell: true writes it, false (a refusal the
   * host showed, or Excel's "Retry" / "No") keeps the editor open on the typed text, `"cancel"`
   * (Excel's "Cancel") closes it without writing. Not asked for Delete, which clears the cell
   * without a check, as in Excel.
   */
  validate?: (sheet: string, row: number, col: number, value: string) => Promise<CellEditorVerdict> | CellEditorVerdict;
  /** A key the host's editors use first (a formula's point mode): true when it did. */
  editorKey?: (e: K) => boolean;
  /**
   * Tab committed the cell (row, col): a runner when Tab there adds an Excel table row (the
   * cell is a table's last cell, `tableRowAtTab`), which then runs after the write instead of
   * the move; null or absent: the usual move right.
   */
  tableRowAtTab?: (row: number, col: number) => (() => unknown) | null;
  /**
   * A value was written at (row, col): a runner when it grows an Excel table (the cell is just
   * below or right of one, `tableExpandAt`), run after the write as its own undo step (Excel's
   * auto-expansion); null or absent: nothing.
   */
  tableExpandAt?: (row: number, col: number) => (() => unknown) | null;
  /**
   * A formula was written at (row, col): a runner when it fills an Excel table column (the cell
   * is a table data cell, `tableColumnFillAt`), run after the write as its own undo step (Excel's
   * calculated column, undone alone as "Undo Calculated Column"); null or absent: nothing.
   */
  tableColumnFillAt?: (row: number, col: number) => (() => unknown) | null;
}

export interface CellEditor<K extends CellEditorKey = CellEditorKey> {
  state(): CellEditorState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: CellEditorState) => void): () => void;
  /** Sets the draft (the editor's input event, a formula hint, a pointed reference). */
  setDraft(draft: string): void;
  setMode(mode: EditorMode): void;
  /** Replaces the session (null drops it without a commit or a focus change, e.g. a new file). */
  setEditing(editing: EditingCell | null): void;
  /**
   * Opens the editor on the active cell. `initial` replaces its content (typing starts: enter
   * mode); without it the cell's input is kept and the editor is in edit mode. False when no
   * editor opens (not editable, read-only, a write in flight, already open).
   */
  open(initial?: string, from?: EditorOrigin): boolean;
  /** A click inside the open editor places the caret: edit mode. */
  onEditorPointer(): void;
  /** Closes the editor without writing and focuses the grid. */
  cancel(): void;
  /** Commits the editor (no write when nothing changed) and moves the selection. */
  commit(move?: EditMove): Promise<void>;
  /** Grid keys that start editing (typing, F2, Enter, Delete, Backspace) or undo/redo; true when handled. */
  handleGridKey(e: K): boolean;
  /** Keys inside the editor (the cell editor and the formula bar). */
  handleEditorKey(e: K): void;
  /** The editor lost focus to `relatedTarget`: commits unless it went to the session's other view. */
  onEditorBlur(e?: { relatedTarget?: unknown }): void;
}

/** A validation's answer: write, keep the editor open, or cancel the edit. */
export type CellEditorVerdict = boolean | "cancel";

const STEPS: Record<Exclude<EditMove, null>, [number, number]> = { down: [1, 0], up: [-1, 0], right: [0, 1], left: [0, -1] };
const ARROWS: Record<string, Exclude<EditMove, null>> = { ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right" };

function textField(target: unknown): EditorTextField | null {
  const el = target as EditorTextField | null | undefined;
  return el && typeof el.selectionStart === "number" ? el : null;
}

export function createCellEditor<K extends CellEditorKey = CellEditorKey>(o: CellEditorOptions<K>): CellEditor<K> {
  const h = o.history;
  let s: CellEditorState = { editing: null, draft: "", mode: "edit", origin: "cell", checking: false };
  const listeners = new Set<(s: CellEditorState) => void>();

  function set(patch: Partial<CellEditorState>) {
    s = { ...s, ...patch };
    for (const fn of [...listeners]) fn(s);
  }

  const readOnly = () => (o.readOnly ? o.readOnly() : h.readOnly());

  function open(initial?: string, from: EditorOrigin = "cell"): boolean {
    if (!o.editable() || readOnly() || h.state().saving || s.editing) return false;
    const a = o.active();
    const original = inputOf(o.cellAt(a.row, a.col));
    set({
      origin: from,
      editing: { row: a.row, col: a.col, original, sheet: o.sheetName() },
      draft: initial ?? original,
      mode: initial === undefined ? "edit" : "enter",
    });
    return true;
  }

  function onEditorPointer() {
    if (s.editing) set({ mode: "edit" });
  }

  function cancel() {
    set({ editing: null });
    o.focusGrid();
  }

  /** The undo step of a written commit: reverts the write's revision, or writes the inputs back. */
  function stepOf(sheet: string, cell: EditingCell, value: string, res: NonNullable<Awaited<ReturnType<EditHistory["write"]>>>): EditStep {
    const cells = res.cells.map((c) => ({ row: c.row, col: c.col, before: c.previous, after: c.value, ...(c.previousFormat ? { beforeFormat: c.previousFormat } : {}) }));
    // Undo reverts the edit's revision, so the file is exactly what it was: the format and
    // height a line break changed, a dynamic array the typed cell was part of, cached values the
    // evaluator cannot compute. Writing the previous input back is the fallback for a write
    // without a revision.
    let revision = res.revisionId;
    if (!revision) return { sheet, cells };
    const replay = async (side: "before" | "after") => {
      if (side === "before") {
        const id = revision!;
        const shown = sheet === o.sheetName() ? o.preview?.(cells.map((c) => ({ row: c.row, col: c.col, value: c.before }))) : undefined;
        // One revert path: the history's transport names the file at undo time. A host that
        // shows another file clears the history first, so that is the file of the edit.
        const undone = !!(await h.revert(id, shown));
        if (undone) for (const c of cells) o.onEdited?.({ sheet, row: c.row, col: c.col, value: c.before });
        return undone;
      }
      const again = await h.write(sheet, [{ row: cell.row, col: cell.col, value }]);
      if (again?.revisionId) revision = again.revisionId;
      if (again) for (const c of again.cells) o.onEdited?.({ sheet, row: c.row, col: c.col, value: c.value });
      return !!again;
    };
    return { sheet, cells, replay };
  }

  async function commit(move: EditMove = null, check = true) {
    const e = s.editing;
    const sheet = e?.sheet ?? o.sheetName();
    if (!e || !sheet) return;
    // Like Excel, open parentheses are closed on commit.
    const value = closeFormula(s.draft);
    if (s.checking) return;
    if (check && o.validate && value !== e.original) {
      let ok = o.validate(sheet, e.row, e.col, value);
      if (typeof ok === "object") {
        set({ checking: true });
        try {
          ok = await ok;
        } finally {
          set({ checking: false });
        }
      }
      if (s.editing !== e) return;
      // Cancelled: the editor closes without a write, as Excel's Cancel.
      if (ok === "cancel") return cancel();
      // Refused: the editor stays open on the typed text, as in Excel.
      if (!ok) return;
    }
    set({ editing: null });
    o.focusGrid();
    const shown = sheet === o.sheetName();
    // Tab on a table's last cell: the table gains a row after the write (Excel).
    const grow = move === "right" && shown ? (o.tableRowAtTab?.(e.row, e.col) ?? null) : null;
    if (move && shown && !grow) o.move(...STEPS[move]);
    if (value === e.original) {
      if (grow) await grow();
      return;
    }
    const res = await h.write(sheet, [{ row: e.row, col: e.col, value }]);
    if (!res) return;
    h.record(stepOf(sheet, e, value, res));
    for (const c of res.cells) o.onEdited?.({ sheet, row: c.row, col: c.col, value: c.value });
    // A value typed next to a table grows it (Excel's auto-expansion), its own undo step.
    const expand = shown && value.trim() ? (o.tableExpandAt?.(e.row, e.col) ?? null) : null;
    if (expand) await expand();
    // A formula typed into a table column fills it (Excel's calculated column), its own undo step.
    const calc = shown && !expand && value.trim().startsWith("=") ? (o.tableColumnFillAt?.(e.row, e.col) ?? null) : null;
    if (calc) await calc();
    if (grow) await grow();
  }

  /** Clears the active cell (Delete): no validation, as in Excel. */
  async function clearActive() {
    if (!open("")) return;
    await commit(null, false);
  }

  function handleGridKey(e: K): boolean {
    if (!o.editable() || s.editing) return false;
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    if (mod && k === "z") {
      void (e.shiftKey ? h.redo() : h.undo());
      return true;
    }
    if (mod && k === "y") {
      void h.redo();
      return true;
    }
    if (mod || e.altKey) return false;
    if (e.key === "F2" || (e.key === "Enter" && !e.shiftKey)) return open();
    if (e.key === "Delete") {
      void clearActive();
      return true;
    }
    if (e.key === "Backspace") return open("");
    if (e.key.length === 1 && !e.isComposing) return open(e.key);
    return false;
  }

  function handleEditorKey(e: K) {
    if (e.isComposing || e.keyCode === 229) return;
    if (o.editorKey?.(e)) return;
    const arrow = ARROWS[e.key];
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey;
    if (arrow && plain && s.mode === "enter") {
      e.preventDefault();
      void commit(arrow);
      return;
    }
    if (CARET_KEYS.has(e.key) && plain) {
      const el = textField(e.target);
      if (!el) return;
      const start = el.selectionStart!;
      const act = caretAction({
        key: e.key,
        shift: !!e.shiftKey,
        value: el.value,
        start,
        end: el.selectionEnd ?? start,
        direction: el.selectionDirection ?? "none",
        multiline: o.multiline?.() ?? el.value.includes("\n"),
      });
      if (act.kind === "handled") {
        e.preventDefault();
        if (act.select) el.setSelectionRange(act.select.start, act.select.end, act.select.direction);
      }
      return;
    }
    if (e.key === "F2") {
      e.preventDefault();
      set({ mode: s.mode === "edit" ? "enter" : "edit" });
      return;
    }
    if (e.key === "Enter" && (e.altKey || (e.ctrlKey && !e.metaKey))) {
      e.preventDefault();
      const el = textField(e.target);
      if (el) {
        // The caret stays after the break (the value is not re-rendered over it).
        el.setRangeText("\n", el.selectionStart!, el.selectionEnd ?? el.selectionStart!, "end");
        set({ draft: el.value });
      } else set({ draft: s.draft + "\n" });
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      void commit(e.shiftKey ? "up" : "down");
    } else if (e.key === "Tab") {
      e.preventDefault();
      void commit(e.shiftKey ? "left" : "right");
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation?.();
      cancel();
    }
  }

  function onEditorBlur(e?: { relatedTarget?: unknown }) {
    const to = e?.relatedTarget as { closest?: (selector: string) => unknown } | null | undefined;
    if (to && typeof to.closest === "function" && to.closest(`[${EDIT_SESSION_ATTR}]`)) return;
    if (s.editing) void commit(null);
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    setDraft: (draft) => set({ draft }),
    setMode: (mode) => set({ mode }),
    setEditing: (editing) => set({ editing }),
    open,
    onEditorPointer,
    cancel,
    commit: (move?: EditMove) => commit(move),
    handleGridKey,
    handleEditorKey,
    onEditorBlur,
  };
}
