/**
 * In-cell editing of the canvas grid. The editor is an HTML input over the cell (IME works); a
 * commit goes to the host (`SheetEditTransport.writeCells`), then the grid reloads its tiles from
 * the file. The file is the truth: the client keeps no copy of cell values, only the session's
 * undo/redo entries (each cell's input before and after). Undo reverts the edit's revision (the
 * file exactly as it was); redo writes the input again.
 *
 * Excel's two editor modes: **enter** (started by typing) — arrow keys commit and move the
 * active cell one step; **edit** (F2, double-click, a click inside the editor) — Left/Right
 * move the caret, Home/End go to the line's ends, Up/Down move between lines and never leave
 * the cell. F2 toggles between them.
 *
 * Writing and history (owner writes, the file version they are based on, refusals, undo/redo)
 * live in amba-office-render's headless `createEditHistory`, the editor session (open, draft,
 * modes, keys, commit) in its `createCellEditor`; this composable mirrors their state into Vue
 * refs and hands them the host's writes and the side effects.
 */
import { computed, onScopeDispose, shallowRef, watch } from "vue";
import type { CellRect, CellRef, OfficeLocale } from "amba-office-render";
import type { EditPreview as OverlayBatch, PendingCell as PendingInput } from "amba-office-render";
import { type CellEditorVerdict, createCellEditor, createEditHistory, type EditStep, isBinarySaveRefusal, type EditingCell, type EditorMode, type GridCell, type ResizeStep } from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetTableCall, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { useSheetTableEdit, type GrownTable, type SheetGridTable } from "./useSheetTableEdit";

/** How long the notice of a column a table took stands. */
const GROWN_MS = 12_000;

export interface SheetEditorOptions {
  /** The host's writes of the shown file. */
  edit: Pick<SheetEditTransport, "writeCells" | "revertOwnerEdit" | SheetTableCall>;
  file: Pick<SheetFileInfo, "has" | "editableFormat" | "binaryExt"> & Partial<Pick<SheetFileInfo, "key">>;
  sheetName: () => string | undefined;
  /** The version (`fileVersion` of the sheet layout) the tiles were read from. */
  fileVersion: () => string | undefined;
  active: () => GridCell;
  cellAt: (row: number, col: number) => CellRef | null;
  /** The language typed numbers are read in. */
  locale?: () => OfficeLocale;
  /** Moves the selection after a commit. */
  move: (dr: number, dc: number) => void;
  /**
   * Selects the cells an undo or redo wrote (Excel puts the selection back on them), called
   * only when they are on the sheet shown.
   */
  selectCells?: (cells: GridCell[]) => void;
  /** Paints values being written until the reloaded tiles hold them. */
  preview?: (cells: PendingInput[]) => OverlayBatch;
  /** Reloads layout and tiles from the file. */
  reload: () => Promise<void> | void;
  /** The grid is closed and reloads nothing any more; its last commits still run. */
  closed?: () => boolean;
  focusGrid: () => void;
  /** Whether the editor shows several lines (wrapped or with breaks): Up/Down move in it. */
  multiline?: () => boolean;
  notify: (key: SheetTextKey, params?: SheetTextParams) => void;
  /** The file is locked by policy: no edit is offered or sent. */
  locked?: () => boolean;
  /** Someone else is writing this file: the grid stays read-only meanwhile. */
  fileBusy?: () => boolean;
  onEdited?: (e: { sheet: string; row: number; col: number; value: string }) => void;
  /** A step was written, undone or redone on `sheet`, whatever sheet is shown. */
  onWritten?: (sheet: string) => void;
  /** Writes one side of a resize step again (undo/redo); true when written. */
  replayResize?: (sheet: string, step: ResizeStep, side: "before" | "after") => Promise<boolean>;
  /**
   * List validation: whether a typed value may be written into the cell. A refusal
   * (`stop`, Retry, No) keeps the editor open; `"cancel"` (Excel's Cancel) closes it unwritten.
   */
  validate?: (sheet: string, row: number, col: number, value: string) => Promise<CellEditorVerdict> | CellEditorVerdict;
  /** Whether a text that came back may be written now (`useSheetKept`). */
  mayReplace?: () => boolean;
  /** Whether the cell shown at a place is surely the one of the layout shown (`useSheetGrid`). Absent: always. */
  grounded?: (row: number, col: number) => boolean;
  /** Whether the cell at a place was read, so that none there means it is empty. */
  cellRead?: (row: number, col: number) => boolean;
  /** The anchor of the spill the sheet had at a cell. */
  spillAnchor?: (row: number, col: number) => { row: number; col: number } | null;
  /** Point mode of a formula: a key in the editors it used first (true). */
  editorKey?: (e: KeyboardEvent) => boolean;
  /**
   * The shown sheet's Excel tables (the layout's `tables`): Tab committing a table's last cell
   * adds a table row, a value typed next to a table grows it (`tables`).
   */
  tables?: () => readonly SheetGridTable[] | null | undefined;
}

export function useSheetEditor(o: SheetEditorOptions) {
  /** The host locks the file: nothing is editable, whatever else is true. */
  const locked = computed(() => !!o.locked?.());
  const editable = computed(() => !locked.value && o.file.has() && o.file.editableFormat());

  const history = createEditHistory({
    transport: o.edit,
    fileVersion: o.fileVersion,
    sheetName: o.sheetName,
    canWrite: () => o.file.has(),
    blocked: () => locked.value || !!o.fileBusy?.(),
    reload: o.reload,
    closed: o.closed,
    notify: o.notify,
    preview: o.preview,
    selectCells: o.selectCells,
    onEdited: o.onEdited,
    onWritten: o.onWritten,
    replayResize: o.replayResize,
    isFormatRefusal: isBinarySaveRefusal,
  });
  // The core's state, mirrored: a new object after every change.
  const state = shallowRef(history.state());
  history.onChange((s) => (state.value = s));
  const undoStack = computed(() => state.value.undoStack);
  const redoStack = computed(() => state.value.redoStack);
  /**
   * A write in flight, or typed cells that wait for a reload to be written: nothing may move them.
   * A host step (planning a sort) may set it so nothing slips in between.
   */
  const saving = computed({ get: () => state.value.saving || state.value.waiting, set: (v: boolean) => history.setSaving(v) });
  // Read-only while someone else writes the file, and for BUSY_MS after a refused save (the
  // event can lag the refusal by a moment).
  const readOnly = computed(() => locked.value || !!o.fileBusy?.() || state.value.busyUntil > state.value.now);

  // A write from outside (another program) ends this session's undo history: ⌘Z then does nothing
  // instead of failing on a file that no longer matches.
  watch(o.fileVersion, (v, prev) => history.fileVersionChanged(v, prev));

  /**
   * `send`: one owner write of this file (cells, a resize, a sort, ...): it gets the version last
   * read or written, then the grid reloads; null when refused (conflict: reload and history
   * cleared, busy: read-only for a while, else a notice). `shown` is settled on success and
   * dropped on refusal; `refused` shows its own text for an `invalid` refusal (true when it did).
   */
  const { send, clearHistory, record, hold } = history;

  /**
   * Excel tables that grow as the owner types: Tab on a table's last cell, a value typed next to
   * a table. The grid's Tab key reaches it through `tables.addRow`.
   */
  const tables = useSheetTableEdit({
    edit: o.edit,
    file: o.file,
    editor: { send, record, editable, readOnly, saving, outsideChanges: history.outsideChanges },
    sheetName: o.sheetName,
    tables: () => o.tables?.(),
    select: (row, col) => o.selectCells?.([{ row, col }]),
    notify: o.notify,
    isEmpty: (row, col) => !!o.cellRead?.(row, col) && !o.cellAt(row, col)?.cell.text,
    onGrown: (table) => {
      const step = undoStack.value.at(-1);
      if (!step) return;
      clearTimeout(grownTimer);
      grownStep.value = { ...table, step };
      grownTimer = setTimeout(() => (grownStep.value = null), GROWN_MS);
    },
  });
  const grownStep = shallowRef<(GrownTable & { step: EditStep }) | null>(null);
  let grownTimer: ReturnType<typeof setTimeout> | undefined;
  onScopeDispose(() => clearTimeout(grownTimer));
  /** Nothing was done since the table grew. */
  const justGrown = () => !!grownStep.value && undoStack.value.at(-1) === grownStep.value.step;
  /**
   * The column a table just took by itself, so that it can be given back. Who types on sees it too:
   * it stands until its time is over or the table no longer has the column.
   */
  const grown = computed(() => (grownStep.value && (justGrown() || (undoStack.value.includes(grownStep.value.step) && tables.standing(grownStep.value))) ? grownStep.value : null));
  /** Takes the table back from that column; what was typed or pasted there stays. */
  function dropGrown(): void {
    const g = grown.value;
    if (!g) return;
    const last = justGrown();
    grownStep.value = null;
    void (last ? undo() : tables.takeBack(g));
  }

  /**
   * The cell editor session: open/commit/cancel, Excel's enter and edit modes, the keys,
   * validation, closing parentheses, typed dates, the undo step reverting the edit's revision
   * through `history.revert`.
   */
  const session = createCellEditor<KeyboardEvent>({
    history,
    sheetName: o.sheetName,
    file: () => o.file.key?.(),
    active: o.active,
    cellAt: o.cellAt,
    locale: o.locale,
    editable: () => editable.value,
    readOnly: () => readOnly.value,
    move: o.move,
    focusGrid: o.focusGrid,
    select: (row, col) => o.selectCells?.([{ row, col }]),
    notify: o.notify,
    multiline: o.multiline,
    preview: o.preview,
    onEdited: o.onEdited,
    validate: o.validate,
    mayReplace: o.mayReplace,
    spillAnchor: o.spillAnchor,
    grounded: o.grounded,
    editorKey: o.editorKey,
    tableRowAtTab: (row, col) => tables.rowAtTab(row, col),
    tableExpandAt: (row, col) => tables.expandAt(row, col),
    // A formula typed into an empty table column fills it, its own undo step.
    tableColumnFillAt: (row, col) => tables.fillAt(row, col),
  });
  // The session's state, mirrored: a new object after every change.
  const editorState = shallowRef(session.state());
  session.onChange((s) => (editorState.value = s));
  /** `sheet`: the edited cell's, kept while a formula points at another sheet. */
  const editing = computed<(GridCell & EditingCell) | null>({ get: () => editorState.value.editing, set: (v) => session.setEditing(v) });
  const draft = computed({ get: () => editorState.value.draft, set: (v: string) => session.setDraft(v) });
  const mode = computed({ get: () => editorState.value.mode, set: (v: EditorMode) => session.setMode(v) });
  /** Where the session was opened: the formula bar keeps the focus, the cell takes it. */
  const origin = computed(() => editorState.value.origin);
  /** Texts that could not be written and wait for their cell. */
  const kept = computed(() => editorState.value.kept);
  /** Cell commits still running or waiting for the one before them. */
  const commits = computed(() => state.value.commits);
  /** The committed text of the open cell is being checked (`validate`). */
  const checking = computed(() => editorState.value.checking);
  const { open, onEditorPointer, cancel, commit, handleGridKey, handleEditorKey, dropKept, bringBack, discard, setAside, leaveCheck, checkOf, leave, leaving, owed, forget } = session;
  // Back on the sheet of a kept text, after the grid committed and selected for the new sheet; in
  // another file the kept texts are said.
  watch([o.sheetName, () => o.file.key?.()], () => session.reopenKept(), { flush: "post" });
  /**
   * From a button, too, while the last text is still being checked: undo is about that text, so it
   * waits for it and never takes the step before.
   */
  const undo = () => (leaveCheck(), history.undo());
  const redo = () => (leaveCheck(), history.redo());
  /** The input lost focus: commit, unless it went to the session's other view (`data-edit-session`). */
  const onEditorBlur = (e?: FocusEvent) => session.onEditorBlur(e);

  return {
    editing,
    draft,
    typedOver: session.typedOver,
    input: session.input,
    writes: session.writes,
    mode,
    origin,
    kept,
    commits,
    checking,
    leaveCheck,
    checkOf,
    dropKept,
    bringBack,
    discard,
    setAside,
    sheetRead: session.sheetRead,
    leave,
    leaving,
    owed,
    forget,
    onEditorPointer,
    saving,
    editable,
    locked,
    readOnly,
    undoStack,
    redoStack,
    grown,
    dropGrown,
    open,
    cancel,
    commit,
    undo,
    redo,
    clearHistory,
    /** The version of the last own write until the layout shows it, else the layout's (`EditHistory.baseVersion`). */
    baseVersion: history.baseVersion,
    /** Versions seen so far that another writer made. */
    outsideChanges: history.outsideChanges,
    /** A sheet's name of now (`EditHistory.sheetNow`). */
    sheetNow: history.sheetNow,
    /** How often cells of a sheet were moved here, or `cells` of it written into; follows the state (`EditHistory.cellsMoved`). */
    cellsMoved: (sheet?: string, cells?: CellRect) => (state.value, history.cellsMoved(sheet, cells)),
    send,
    record,
    hold,
    handleGridKey,
    handleEditorKey,
    onEditorBlur,
    tables,
  };
}

export type SheetEditor = ReturnType<typeof useSheetEditor>;
