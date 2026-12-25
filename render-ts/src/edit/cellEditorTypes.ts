/** The types of the cell editor session (`cellEditor.ts`). */
import type { NumberLocale, OfficeLocale } from "./numberLocale.js";
import type { CellRef, CellSource } from "../grid/cellSource.js";
import type { CellEditorKey } from "./cellEditorKeys.js";
import type { EditHistory, EditNoticeKey, EditPreview, PendingCell } from "./editHistory.js";
import type { TextTrack } from "./textTracks.js";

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
  /**
   * Only Enter writes it: the text could not be written and is back in its cell, or another writer
   * changed or moved the cell under it (`sheetRead`).
   */
  kept?: boolean;
  /** An input rule sent it back, not the file: leaving the cell writes it, as any other text. */
  byRule?: boolean;
  /** What another writer put into the cell since the text was typed, as an editor shows it. */
  theirs?: string;
  /** Another writer moved the cell: the text went with it. */
  moved?: boolean;
  /**
   * Rows or columns may have moved, and nobody knows where the cell is: Enter does not write the
   * text, it lets it wait. Once the user has gone to the cell with it (`asked`), Enter writes it there.
   */
  lost?: boolean;
  asked?: boolean;
}

/** A typed text that could not be written, waiting to go back into its cell. */
export interface KeptText {
  /** Its own, also after it was back in its cell: two texts may name the same cell. The later one typed has the higher number. */
  readonly id: number;
  readonly sheet: string;
  readonly row: number;
  readonly col: number;
  readonly value: string;
  /** What its cell held when the text was typed: another value there now is another writer's. */
  readonly original: string;
  /** The user had gone on: it goes back only when asked (`bringBack`, or opening its cell). */
  readonly waits: boolean;
  /** Its address may be another cell's by now (`EditingCell.lost`). */
  readonly lost: boolean;
  /** The signs its numbers are typed with, when the host said them (`CellEditorOptions.locale`). */
  readonly numbers?: NumberLocale;
}

/** A typed text the file does not have. Whoever stores one stores its `numbers`: `1.234` is two numbers. */
export type OwedCellText = Pick<KeptText, "sheet" | "row" | "col" | "value" | "numbers">;

/** The session's state; a new object after every change. */
export interface CellEditorState {
  readonly editing: EditingCell | null;
  readonly draft: string;
  readonly mode: EditorMode;
  readonly origin: EditorOrigin;
  /**
   * A host validation is pending: a second commit of the same session (blur after Enter) is
   * dropped, and a key that goes on (`goesOn`) leaves the cell (`leaveCheck`).
   */
  readonly checking: boolean;
  /** Texts not written that are not back in their cell yet (another cell is open, or their sheet is not shown). */
  readonly kept: readonly KeptText[];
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

/** The attribute that marks the session's views (cell editor, formula bar): focus moving between them keeps it open. */
export const EDIT_SESSION_ATTR = "data-edit-session";

export interface CellEditorOptions<K extends CellEditorKey = CellEditorKey> {
  /** The history writes go through and steps are recorded in. */
  history: EditHistory;
  /** The sheet shown. */
  sheetName: () => string | undefined;
  /** The file shown (any key of it): a commit that waited is never written into another one. */
  file?: () => string | undefined;
  /** The active cell. */
  active: () => { row: number; col: number };
  /** A cell's data (the editor opens on its input, `inputOf`). */
  cellAt: (row: number, col: number) => CellRef | null;
  /**
   * How numbers are typed. An editor keeps the signs it opened with, and its write, its undo and redo
   * and its kept text say them when they are others by then (`SpreadsheetCellInput.numbers`).
   */
  locale?: () => OfficeLocale;
  /** Whether this file can be edited at all (a writable workbook, not locked). */
  editable: () => boolean;
  /** Read-only for now (default: `history.readOnly()`): no editor opens. */
  readOnly?: () => boolean;
  /** Moves the selection after a commit (only when the edited sheet is shown). */
  move: (dr: number, dc: number) => void;
  focusGrid: () => void;
  /** Selects and reveals a cell of the sheet shown: a text not written goes back into it. */
  select?: (row: number, col: number) => void;
  /** Why no editor opened during a write, and texts that cannot go back into their cell now. */
  notify?: (key: EditNoticeKey, params?: Record<string, string | number>) => void;
  /** Whether the editor shows several lines (wrapped or with breaks): Up/Down move in it. */
  multiline?: () => boolean;
  /** Paints the texts that are being written or wait for it, and the previous values while an undo of a commit reverts its revision. */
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
  /** Whether a text that came back may be written now: false until the user could see what its cell holds. */
  mayReplace?: () => boolean;
  /** Whether the cell shown at a place is surely the one of the layout shown (`useSheetGrid`). Absent: always. */
  grounded?: (row: number, col: number) => boolean;
  /** The anchor of the spill the sheet had at a cell: such a cell holds a result, nothing is written in it. */
  spillAnchor?: (row: number, col: number) => { row: number; col: number } | null;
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
  /** @deprecated since 0.5: an edited number is read as a typed one is. It does nothing. */
  typedOver(byUndo?: boolean): void;
  /** What a commit would write for the draft. */
  input(): string;
  /** Whether a commit would put into the cell what `text`, written with the signs of now, does. */
  writes(text: string): boolean;
  setMode(mode: EditorMode): void;
  /** Replaces the session (null drops it without a commit or a focus change, e.g. a new file). */
  setEditing(editing: EditingCell | null): void;
  /**
   * Opens the editor on the active cell. `initial` replaces its content (typing starts: enter
   * mode); without it the cell's input is kept and the editor is in edit mode. False when no
   * editor opens (not editable, read-only, already open, or a write in flight that may move
   * cells: that one is said through `notify`). While a cell commit is written it opens.
   */
  open(initial?: string, from?: EditorOrigin): boolean;
  /** A click inside the open editor places the caret: edit mode. */
  onEditorPointer(): void;
  /** Closes the editor without writing and focuses the grid. */
  cancel(): void;
  /**
   * Commits the editor (no write when nothing changed) and moves the selection. The write waits
   * for the commits before it. A text that could not be written is kept (`CellEditorState.kept`).
   */
  commit(move?: EditMove): Promise<void>;
  /** Grid keys that start editing (typing, F2, Enter, Delete, Backspace) or undo/redo; true when handled. */
  handleGridKey(e: K): boolean;
  /** Keys inside the editor (the cell editor and the formula bar). */
  handleEditorKey(e: K): void;
  /** The editor lost focus to `relatedTarget`: commits unless it went to the session's other view. */
  onEditorBlur(e?: { relatedTarget?: unknown }): void;
  /**
   * The user goes on (types, presses another cell) while the text just committed is still being
   * checked: the editor closes and the selection moves now; the text is written once its check
   * allows it, after the commits before it. Refused, it goes back into its cell like a text that
   * could not be saved. False when no check is pending.
   */
  leaveCheck(): boolean;
  /**
   * Whose check of `value` for the cell this is: `"open"` while the editor waits for it, `"left"`
   * when the user went on, `"gone"` when the text was given up. A host shows a dialog only for an
   * open one: for a text that was left it would take the keys meant for the next cell.
   */
  checkOf(sheet: string, row: number, col: number, value: string): "open" | "left" | "gone";
  /** Opens the editor on a kept text of the sheet shown. False when it cannot now. */
  bringBack(text: KeptText): boolean;
  /** Gives one kept text up. */
  discard(text: KeptText): void;
  /** Closes the editor on a text only Enter may write: it waits in `kept`. False for any other cell: leaving that one commits it. */
  setAside(): boolean;
  /**
   * The sheet shown was read again: its cells as they were (null when they are not at hand) and as
   * they are, and the version of now. Typed texts stay on their cells, and only Enter writes one whose
   * cell another writer changed. Called right as the new version is shown.
   */
  sheetRead(old: CellSource | null, next: CellSource | null, version: string | undefined): void;
  /** Opens the editor on the next kept text of the sheet shown (the host calls it on another sheet). */
  reopenKept(): void;
  /** Forgets the kept texts of `sheet` (it is gone). */
  dropKept(sheet: string): void;
  /**
   * The grid goes away (closed, another file shown, its window closes) and the host sees the texts
   * to their end: it commits the open cell, waits for the commits, then takes what `owed` lists.
   * While on, no cell opens, a text that is not written is kept and stays out of its cell, and
   * nothing is written over a change another writer made since the text's cell was opened.
   */
  leave(on: boolean): void;
  leaving(): boolean;
  /** Typed texts the file does not have: refused, on their way, and in the open cell. */
  owed(): OwedCellText[];
  /** Gives up every text `owed` lists: the host has taken them. */
  forget(): void;
}

/** A commit from its Enter until it is finished. Internal. */
export interface Commit {
  readonly id: number;
  readonly file: string | undefined;
  sheet: string;
  cell: EditingCell;
  readonly value: string;
  /** The signs `value` was typed with. */
  readonly numbers?: NumberLocale;
  readonly track: TextTrack;
  /** What its cell holds in the file, as far as known. */
  original: string;
  /** A typed text, not a Delete. */
  readonly typed: boolean;
  /** The user stayed on its cell: refused by the file, its text goes back there. */
  readonly stays: boolean;
  /** Refused by the file after the user went on: its text goes back only when asked. */
  waits?: boolean;
  /** Adds a table row afterwards, which can move cells. */
  readonly grow: (() => unknown) | null;
  /** What a table does after it, by the tables of its sheet when it was left: for when another sheet is shown by then. None behind another write, which may change these tables. */
  readonly after: { expand: (() => unknown) | null; fill: (() => unknown) | null } | null;
  /** `EditHistory.conflicts` when it was committed. */
  readonly conflicts: number;
  /** It was queued behind another write. */
  readonly waited: boolean;
  /** Its check, when the user went on before the answer: nothing is written before it. */
  readonly verdict: Promise<CellEditorVerdict> | null;
  /** That check said yes. */
  allowed?: boolean;
  started: boolean;
  /** Its write has begun. */
  sent?: boolean;
  /** Its write has an answer: the grid takes over, or the text is gone. */
  answered?: boolean;
  refused: boolean;
  /** `EditHistory.outsideChanges` when its cell was opened. */
  readonly outside: number;
  /** The file has its text. */
  landed?: boolean;
  /** The user or the host gave it up: it is neither written nor kept. */
  dropped?: boolean;
  /** Its check did not allow it. */
  byRule?: boolean;
  /** Its check failed, and the reason was shown. */
  said?: boolean;
}

/** A validation's answer: write, keep the editor open, or cancel the edit. */
export type CellEditorVerdict = boolean | "cancel";
