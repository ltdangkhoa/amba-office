/**
 * Insert and delete whole rows and columns of a grid, headless, Excel-like:
 *
 * - the right-click entries: on row headers "insert above/below" and "delete", on column headers
 *   "insert left/right" and "delete", on cells all six; the count is the selection's rows or
 *   columns (`structureMenu`, labels as keys for the host to translate);
 * - ⌘⇧= / Ctrl+Shift+= (or Ctrl++) inserts, ⌘- / Ctrl+- deletes: at once when whole rows or
 *   columns are selected (the sheet's full column or row range, as header clicks select:
 *   `wholeOf`), else Excel's dialog: Insert offers shift cells right, shift cells
 *   down, entire row, entire column; Delete offers shift cells left, shift cells up, entire
 *   row, entire column (`structureDialogOptions`; the shifts only with a transport that has
 *   `shiftCells`). `openDialog` opens it from a menu ("Insert…" / "Delete…" on cells).
 *
 * The whole sheet (the corner, ⌘A twice) is Excel's special case: Insert is greyed out (there is
 * nothing left to push off the sheet) and ⌘⇧= does nothing; Delete clears the sheet as one write
 * (`delete` of every row, which the engine runs as one clear of the sheet's content, never row by
 * row: `sheetInsertAllowed`, the entries' `disabled`).
 *
 * A shift of cells is one write too (`transport.shiftCells`); its refusals (a table, a pivot
 * table, part of an array or merge, a rule range the band cuts, data pushed off the sheet) get
 * their notice (`shiftRefusalKey`).
 *
 * One owner write (`transport.changeStructure`) through the host's writer; the host reloads its
 * layout and tiles and the selection keeps its rows/columns, as in Excel. One undo step: undo
 * reverts the write's revision, redo runs the change again. Without a revision no step is kept.
 *
 * Framework-free: the dialog is plain state announced through `onChange`.
 */
import { busyNow } from "./busyNow.js";
import type { CellRect } from "../grid/geometry.js";
import type { CellShift, SheetRange, StructureAction, StructureAxis, StructureTransport } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";
import { placeHolds, writePlace, type WritePlace } from "./writePlace.js";

/** One insert or delete: `count` rows or columns at `at` (insert: before `at`). */
export interface StructureChange {
  axis: StructureAxis;
  action: StructureAction;
  at: number;
  count: number;
}

/** Rows of a worksheet (Excel's grid: 1..1048576). */
export const SHEET_ROWS = 1_048_576;
/** Columns of a worksheet (Excel's grid: A..XFD). */
export const SHEET_COLS = 16_384;
/** Every cell of a sheet. */
export const ALL_CELLS: CellRect = { firstRow: 0, firstCol: 0, lastRow: SHEET_ROWS - 1, lastCol: SHEET_COLS - 1 };

/**
 * Whether `r` is whole rows / whole columns, as Excel reads a selection: whole columns only
 * when it spans every row of the sheet (rows 1..1048576: a column header click, `A:A`), whole
 * rows only when it spans every column (A..XFD: a row header click, `1:1`). The used range does
 * not count: C1:D202 on data ending at row 202 is cells, and Insert / Delete ask how to shift
 * them. A selection of the whole sheet is whole rows. `geo` null (no layout yet): nothing is
 * whole. A host selecting from headers selects to `SHEET_ROWS - 1` / `SHEET_COLS - 1`.
 */
export function wholeOf(r: CellRect, geo?: { lastRow: number; lastCol: number } | null): StructureAxis | null {
  if (geo === null) return null;
  if (r.firstCol <= 0 && r.lastCol >= SHEET_COLS - 1) return "rows";
  if (r.firstRow <= 0 && r.lastRow >= SHEET_ROWS - 1) return "cols";
  return null;
}

/** Whether `r` is the whole sheet (every row and every column). */
function wholeSheet(r: CellRect): boolean {
  return r.firstRow <= 0 && r.firstCol <= 0 && r.lastRow >= SHEET_ROWS - 1 && r.lastCol >= SHEET_COLS - 1;
}

/**
 * Whether rows, columns or cells may be inserted at the selection `r`: never on the whole sheet,
 * as in Excel (a host greys out its own "Insert…" entries with it).
 */
export function sheetInsertAllowed(r: CellRect): boolean {
  return !wholeSheet(r);
}

/** Whether `c` inserts every row or every column of the sheet (nothing could stay on it). */
function insertsWholeAxis(c: StructureChange): boolean {
  return c.action === "insert" && c.count >= (c.axis === "rows" ? SHEET_ROWS : SHEET_COLS);
}

/** The change for the selection `r`: insert before (above/left) or after it, or delete it. */
export function changeFor(r: CellRect, axis: StructureAxis, action: StructureAction, after = false): StructureChange {
  const [first, last] = axis === "rows" ? [r.firstRow, r.lastRow] : [r.firstCol, r.lastCol];
  return { axis, action, at: action === "insert" && after ? last + 1 : first, count: last - first + 1 };
}

/** The key naming what changed: "row", "rows", "column", "columns" (`{ n }` is the count). */
export type StructureWhatKey = "canvas_what_row" | "canvas_what_rows" | "canvas_what_col" | "canvas_what_cols";

export function structureWhatKey(axis: StructureAxis, n: number): StructureWhatKey {
  return axis === "rows" ? (n > 1 ? "canvas_what_rows" : "canvas_what_row") : n > 1 ? "canvas_what_cols" : "canvas_what_col";
}

/** The menu labels' keys (`{ what }` is the translated `StructureWhatKey`). */
export type StructureMenuKey = "canvas_menu_insert_above" | "canvas_menu_insert_below" | "canvas_menu_insert_left" | "canvas_menu_insert_right" | "canvas_menu_delete";

/** One right-click entry; the host translates `labelKey` with `{ what: t(whatKey, { n }) }`. */
export interface StructureMenuEntry {
  id: "insert-rows-above" | "insert-rows-below" | "insert-cols-left" | "insert-cols-right" | "delete-rows" | "delete-cols";
  labelKey: StructureMenuKey;
  whatKey: StructureWhatKey;
  n: number;
  icon: string;
  change: StructureChange;
  /** Shown greyed out, not run: an insert on the whole sheet. */
  disabled?: true;
}

/**
 * The right-click entries for the selection `r`: rows' entries unless whole columns are selected,
 * columns' entries unless whole rows are; inserts first, then deletes. On the whole sheet the
 * inserts are `disabled` and the delete clears the sheet (every row, one write).
 */
export function structureMenu(r: CellRect, geo?: { lastRow: number; lastCol: number } | null): StructureMenuEntry[] {
  const whole = wholeOf(r, geo);
  const sheet = whole !== null && wholeSheet(r);
  const rows = r.lastRow - r.firstRow + 1;
  const cols = r.lastCol - r.firstCol + 1;
  const out: StructureMenuEntry[] = [];
  const add = (id: StructureMenuEntry["id"], labelKey: StructureMenuKey, axis: StructureAxis, action: StructureAction, after: boolean, icon: string) => {
    const n = axis === "rows" ? rows : cols;
    const disabled = action === "insert" && sheet ? { disabled: true as const } : {};
    out.push({ id, labelKey, whatKey: structureWhatKey(axis, n), n, icon, change: changeFor(r, axis, action, after), ...disabled });
  };
  if (whole !== "cols") {
    add("insert-rows-above", "canvas_menu_insert_above", "rows", "insert", false, "mdi:table-row-plus-before");
    add("insert-rows-below", "canvas_menu_insert_below", "rows", "insert", true, "mdi:table-row-plus-after");
  }
  if (whole !== "rows") {
    add("insert-cols-left", "canvas_menu_insert_left", "cols", "insert", false, "mdi:table-column-plus-before");
    add("insert-cols-right", "canvas_menu_insert_right", "cols", "insert", true, "mdi:table-column-plus-after");
  }
  if (whole !== "cols") add("delete-rows", "canvas_menu_delete", "rows", "delete", false, "mdi:table-row-remove");
  if (whole !== "rows") add("delete-cols", "canvas_menu_delete", "cols", "delete", false, "mdi:table-column-remove");
  return out;
}

/** The parts of a key event the structure keys read (a DOM `KeyboardEvent` fits). */
export interface StructureKey {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  /** The key is held: a refused action says so once, not at every repeat. */
  repeat?: boolean;
}

/** ⌘⇧= / Ctrl++ → insert, ⌘- → delete, else null (no modifier, ⌥ held or another key). */
export function structureKeyAction(e: StructureKey): StructureAction | null {
  if (!(e.ctrlKey || e.metaKey) || e.altKey) return null;
  if ((e.key === "=" && e.shiftKey) || e.key === "+") return "insert";
  if (e.key === "-" && !e.shiftKey) return "delete";
  return null;
}

/** A choice of the Insert / Delete dialog: shift the cells, or entire rows / columns. */
export type StructureChoice = "shift-right" | "shift-down" | "shift-left" | "shift-up" | StructureAxis;

/** The dialog's labels' keys. */
export type StructureChoiceKey =
  | "canvas_structure_shift_right"
  | "canvas_structure_shift_down"
  | "canvas_structure_shift_left"
  | "canvas_structure_shift_up"
  | "canvas_structure_entire_row"
  | "canvas_structure_entire_col";

/** One option of the dialog, in Excel's order. */
export interface StructureDialogOption {
  choice: StructureChoice;
  labelKey: StructureChoiceKey;
}

/**
 * The dialog's options, as Excel's Insert (shift right, shift down, entire row, entire column)
 * and Delete (shift left, shift up, entire row, entire column); without `shift` (no
 * `shiftCells` in the transport) only the entire row and column.
 */
export function structureDialogOptions(action: StructureAction, shift = true): StructureDialogOption[] {
  const shifts: StructureDialogOption[] =
    action === "insert"
      ? [
          { choice: "shift-right", labelKey: "canvas_structure_shift_right" },
          { choice: "shift-down", labelKey: "canvas_structure_shift_down" },
        ]
      : [
          { choice: "shift-left", labelKey: "canvas_structure_shift_left" },
          { choice: "shift-up", labelKey: "canvas_structure_shift_up" },
        ];
  return [...(shift ? shifts : []), { choice: "rows", labelKey: "canvas_structure_entire_row" }, { choice: "cols", labelKey: "canvas_structure_entire_col" }];
}

/**
 * The option the dialog starts on, as Excel picks it from the selection's shape: a selection
 * taller than wide shifts sideways (insert right, delete left), any other shifts vertically
 * (insert down, delete up). Without `shift`: entire rows.
 */
export function defaultStructureChoice(action: StructureAction, r: CellRect, shift = true): StructureChoice {
  if (!shift) return "rows";
  const tall = r.lastRow - r.firstRow > r.lastCol - r.firstCol;
  if (action === "insert") return tall ? "shift-right" : "shift-down";
  return tall ? "shift-left" : "shift-up";
}

/** The shift of a dialog choice, or null for entire rows / columns. */
export function choiceShift(c: StructureChoice): CellShift | null {
  return c.startsWith("shift-") ? (c.slice(6) as CellShift) : null;
}

/** The notices of a refused shift of cells. */
export type ShiftRefusalKey =
  | "canvas_shift_refused_table"
  | "canvas_shift_refused_pivot"
  | "canvas_shift_refused_array"
  | "canvas_shift_refused_merge"
  | "canvas_shift_refused_rule"
  | "canvas_shift_refused_end"
  | "canvas_shift_refused_object";

/** The notice of a shift of cells the host refused (the engine's reason), or null. */
export function shiftRefusalKey(message: string): ShiftRefusalKey | null {
  if (!/(inserting|deleting) cells \(shift /.test(message)) return null;
  if (/ table '/.test(message)) return "canvas_shift_refused_table";
  if (/pivot table/.test(message)) return "canvas_shift_refused_pivot";
  if (/array formula|spill/.test(message)) return "canvas_shift_refused_array";
  if (/merged cells/.test(message)) return "canvas_shift_refused_merge";
  if (/off the end of the sheet/.test(message)) return "canvas_shift_refused_end";
  if (/picture, shape or chart/.test(message)) return "canvas_shift_refused_object";
  if (/ range /.test(message)) return "canvas_shift_refused_rule";
  return null;
}

/** The Insert / Delete dialog: the action asked for and the option chosen so far. */
export interface StructureDialog {
  readonly action: StructureAction;
  readonly choice: StructureChoice;
}

export interface StructureEditState {
  readonly dialog: StructureDialog | null;
}

/**
 * The notices structure edits report; `canvas_inserted`/`canvas_deleted` come with the change,
 * `canvas_cells_inserted`/`canvas_cells_deleted` (a shift of cells) with `cells` too.
 */
export type StructureNoticeKey = "canvas_inserted" | "canvas_deleted" | "canvas_cells_inserted" | "canvas_cells_deleted" | "canvas_edit_busy_notice" | "canvas_edit_conflict" | ShiftRefusalKey;

/** A shift of cells: the range inserted or deleted and where the others go. */
export interface CellShiftChange {
  range: SheetRange;
  shift: CellShift;
}

export interface StructureEditOptions {
  transport: StructureTransport;
  writer: EditWriter;
  /** The sheet's extent (a `SheetGeometry` fits), null before a layout. */
  geometry: () => { lastRow: number; lastCol: number } | null;
  /** The sheet shown. */
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`): a change refuses a write that waited. */
  fileMark?: () => string;
  selection: () => CellRect;
  /** Whether the file may be edited at all (no structure entries or keys otherwise). */
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** A cell editor is open. */
  editing: () => boolean;
  saving: () => boolean;
  /**
   * `change`: what was inserted or deleted (for `canvas_inserted` / `canvas_deleted`); `cells`:
   * the shift (for `canvas_cells_inserted` / `canvas_cells_deleted`, `{ count }` cells).
   */
  notify: (key: StructureNoticeKey, change?: StructureChange, cells?: CellShiftChange) => void;
}

export interface StructureEdit {
  state(): StructureEditState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: StructureEditState) => void): () => void;
  /** Whether an insert or delete may run now (editable, not read-only, no editor open). */
  canEdit(): boolean;
  /** The right-click entries for the selection; none when the file is not editable. */
  menu(): StructureMenuEntry[];
  /** The place of a command chosen now (`run`'s `at`, for a menu that stays open). */
  here(): WritePlace;
  /** Runs `c` on the shown sheet, or on the one of `at`, and records its undo step; true when written. */
  run(c: StructureChange, at?: WritePlace): Promise<boolean>;
  /** Inserts (right, down) or deletes (left, up) the cells of `range`, one undo step; true when written. */
  shiftCells(range: SheetRange, shift: CellShift): Promise<boolean>;
  /** ⌘⇧= / ⌘- on the grid; true when handled (the host then prevents the default). */
  handleKey(e: StructureKey): boolean;
  /** Opens the Insert / Delete dialog for the selection (a menu's "Insert…" / "Delete…"). */
  openDialog(action: StructureAction): void;
  /** The open dialog's options (`structureDialogOptions` for its action), [] when closed. */
  dialogOptions(): StructureDialogOption[];
  /** Changes the dialog's choice (one of its options). */
  setDialogChoice(choice: StructureChoice): void;
  /** The dialog's OK: the chosen shift or entire rows / columns of the selection (`choice` overrides the state's). */
  confirm(choice?: StructureChoice): Promise<boolean>;
  /** Closes the dialog without a write. */
  cancel(): void;
}

export function createStructureEdit(o: StructureEditOptions): StructureEdit {
  let s: StructureEditState = { dialog: null };
  /** The sheet the open dialog is about: its OK takes the selection of that moment, on this sheet only. */
  let dialogSheet: string | undefined;
  const listeners = new Set<(s: StructureEditState) => void>();
  function set(dialog: StructureDialog | null) {
    s = { dialog };
    for (const fn of listeners) fn(s);
  }

  const canEdit = () => o.editable() && !o.readOnly() && !o.editing();

  const canShift = () => typeof o.transport.shiftCells === "function";

  /** One write and its undo step (undo reverts the revision, redo sends again). */
  async function write(sheet: string, send: () => Promise<{ fileVersion: string; revisionId: string | null } | null>, done: () => void): Promise<boolean> {
    const res = await send();
    if (!res) return false;
    done();
    let revision = res.revisionId;
    if (revision) {
      o.writer.record({
        sheet,
        cells: [],
        moves: [sheet],
        replay: async (side) => {
          if (side === "before") {
            const id = revision;
            return !!(id && (await o.writer.send((base) => o.transport.revertOwnerEdit(id, base))));
          }
          const r = await send();
          if (r) revision = r.revisionId;
          return !!r;
        },
      });
    }
    return true;
  }

  /** The sheet a change goes to; null, with its notice when it had waited, when it cannot run. */
  function sheetFor(at?: WritePlace): string | null {
    if (at && !placeHolds(o, at)) {
      o.notify("canvas_edit_conflict");
      return null;
    }
    const sheet = at ? at.sheet : o.sheetName();
    if (sheet && canEdit() && !o.saving()) return sheet;
    if (at || busyNow(o)) o.notify("canvas_edit_busy_notice");
    return null;
  }

  async function run(c: StructureChange, at?: WritePlace): Promise<boolean> {
    if (insertsWholeAxis(c)) return false;
    const sheet = sheetFor(at);
    if (!sheet) return false;
    const send = () => o.writer.send((base) => o.transport.changeStructure(sheet, c.axis, c.action, c.at, c.count, base));
    return write(sheet, send, () => o.notify(c.action === "insert" ? "canvas_inserted" : "canvas_deleted", c));
  }

  async function shiftCells(range: SheetRange, shift: CellShift): Promise<boolean> {
    const call = o.transport.shiftCells;
    const sheet = call ? sheetFor() : null;
    if (!sheet || !call) return false;
    const r = { firstRow: range.firstRow, lastRow: range.lastRow, firstCol: range.firstCol, lastCol: range.lastCol };
    const refused = (message: string) => {
      const key = shiftRefusalKey(message);
      if (key) o.notify(key);
      return !!key;
    };
    const send = () => o.writer.send((base) => call(sheet, r, shift, base), undefined, refused);
    const insert = shift === "right" || shift === "down";
    return write(sheet, send, () => o.notify(insert ? "canvas_cells_inserted" : "canvas_cells_deleted", undefined, { range: r, shift }));
  }

  function ask(action: StructureAction) {
    dialogSheet = o.sheetName();
    set({ action, choice: defaultStructureChoice(action, o.selection(), canShift()) });
  }

  function openDialog(action: StructureAction) {
    if (!o.editable() || o.editing()) return;
    if (action === "insert" && !sheetInsertAllowed(o.selection())) return;
    if (busyNow(o)) return o.notify("canvas_edit_busy_notice");
    ask(action);
  }

  function handleKey(e: StructureKey): boolean {
    if (!o.editable() || o.editing()) return false;
    const action = structureKeyAction(e);
    if (!action) return false;
    if (busyNow(o)) {
      if (!e.repeat) o.notify("canvas_edit_busy_notice");
      return true;
    }
    const r = o.selection();
    const whole = wholeOf(r, o.geometry());
    // ⌘⇧= on the whole sheet does nothing (taken, so the browser does not zoom).
    if (whole && action === "insert" && wholeSheet(r)) return true;
    if (whole) void run(changeFor(r, whole, action));
    else ask(action);
    return true;
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    canEdit,
    menu: () => (o.editable() ? structureMenu(o.selection(), o.geometry()) : []),
    here: () => writePlace(o),
    run,
    shiftCells,
    handleKey,
    openDialog,
    dialogOptions: () => (s.dialog ? structureDialogOptions(s.dialog.action, canShift()) : []),
    setDialogChoice(choice) {
      const d = s.dialog;
      if (d && d.choice !== choice && structureDialogOptions(d.action, canShift()).some((x) => x.choice === choice)) set({ ...d, choice });
    },
    async confirm(choice) {
      const d = s.dialog;
      if (!d) return false;
      set(null);
      const c = choice ?? d.choice;
      if (!structureDialogOptions(d.action, canShift()).some((x) => x.choice === c)) return false;
      if (dialogSheet !== o.sheetName()) return false;
      if (!canEdit() || o.saving()) {
        o.notify("canvas_edit_busy_notice");
        return false;
      }
      const sel = o.selection();
      const shift = choiceShift(c);
      if (shift) return shiftCells(sel, shift);
      return run(changeFor(sel, c as StructureAxis, d.action));
    },
    cancel() {
      if (s.dialog) set(null);
    },
  };
}
