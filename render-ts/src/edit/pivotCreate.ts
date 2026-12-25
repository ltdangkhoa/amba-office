/**
 * "Create pivot from selection" in a spreadsheet grid, headless:
 *
 * - the cell menu entry (`menu`, on an `.xlsx`/`.xlsm` file that can be edited) plans the block
 *   around the selection with the sort's planner (`transport.planSort`: the header row plus
 *   data) and opens a dialog on it (`dialog`: the block and its trimmed header names); a block
 *   without data rows opens nothing and says so;
 * - the dialog's choices are rows (an optional date group on the first one), columns, one or
 *   more values with one aggregate, filters, and a new sheet or a cell of this sheet
 *   (`pivotInput` turns them into the host's input);
 * - OK (`confirm`) creates the pivot as one owner edit through `transport.createPivot`, shows
 *   the pivot's sheet and may open the field panel on it. One undo step: undo reverts the
 *   revision (the pivot, its sheet and its parts go away together) and shows the source sheet
 *   again; redo creates it again. A refusal shows the host's reason.
 *
 * Framework-free: the dialog is plain state announced through `onChange`; labels and notices are
 * keys for the host to translate.
 */
import type { OfficeLocale } from "./numberLocale.js";
import { busyNow } from "./busyNow.js";
import { colLetters } from "../grid/sheetLayout.js";
import type { PivotAggName, PivotCreateInput, PivotCreateTransport, SheetRect } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";
import { pivotFormat } from "./pivotRefresh.js";
import { pivotCreateRefusal, pivotRefusalText, type PivotRefusalInfo, type PivotRefusalKey, type PivotRefusedKey } from "./pivotRefusal.js";
import { cellsPlace, placeHolds, placeLostKey, type PlaceLostKey, type WritePlace } from "./writePlace.js";

/** The aggregate of the dialog's values. */
export type PivotAgg = PivotAggName;
/** The date group of the first row field; "" for none. */
export type DateGroup = "" | "years" | "quarters" | "months";

/** The open dialog: the planned block and its header names. */
export interface PivotCreateDialog {
  sheet: string;
  range: SheetRect;
  headers: string[];
}

/** The dialog's choices. `at` is a cell of the current sheet, or null for a new sheet. */
export interface PivotChoice {
  rows: string[];
  group: DateGroup;
  cols: string[];
  /** One value column or several, each with `agg`. */
  value: string | string[];
  agg: PivotAgg;
  filters: string[];
  at: string | null;
}

/** `B2:E40` of a 0-based block (always two corners, even for one cell). */
export function pivotRangeA1(r: SheetRect): string {
  return `${colLetters(r.firstCol + 1)}${r.firstRow + 1}:${colLetters(r.lastCol + 1)}${r.lastRow + 1}`;
}

/** `'Sheet name'!` as a formula writes it: quoted unless the name is a plain identifier. */
export function sheetRef(sheet: string): string {
  return /^[A-Za-z_][A-Za-z0-9_.]*$/.test(sheet) ? `${sheet}!` : `'${sheet.replace(/'/g, "''")}'!`;
}

/** The host input of a dialog and its choices. */
export function pivotInput(d: PivotCreateDialog, c: PivotChoice): PivotCreateInput {
  const rows = c.rows.map((r, i) => (i === 0 && c.group ? `${r}:${c.group}` : r));
  const at = c.at?.trim() ? `${sheetRef(d.sheet)}${c.at.trim().toUpperCase()}` : null;
  const values = (Array.isArray(c.value) ? c.value : [c.value]).map((field) => ({ field, agg: c.agg }));
  return { source: `${sheetRef(d.sheet)}${pivotRangeA1(d.range)}`, rows, cols: c.cols, values, filters: c.filters, at };
}

/** The create entry's label key. */
export type PivotCreateMenuKey = "canvas_pivot_create";
/** The notices a create reports: nothing to pivot (a warning), created (`{ sheet }`), a refusal (`{ reason }`, a warning). */
export type PivotCreateNoticeKey = "canvas_pivot_create_nothing" | "canvas_pivot_created" | "canvas_edit_busy_notice" | PlaceLostKey | PivotRefusedKey;

/** The right-click entry; the host translates `labelKey`. */
export interface PivotCreateEntry {
  id: "pivot-create";
  labelKey: PivotCreateMenuKey;
  icon: string;
  disabled: boolean;
  run(): void;
}

export interface PivotCreateState {
  readonly dialog: PivotCreateDialog | null;
}

export interface PivotCreateOptions {
  transport: PivotCreateTransport;
  writer: EditWriter;
  /** Whether the host can reach the file now (a plan is made only then). */
  hasFile: () => boolean;
  /** The file's name or path: its extension says whether it can hold pivots. */
  fileName: () => string;
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`): a change refuses a write that waited. */
  fileMark?: () => string;
  /** How often this session moved cells of a sheet (`WritePlaceOptions.cellsMoved`): no pivot is made from a range that moved. */
  cellsMoved?: (sheet: string) => number;
  /** The selection the plan starts from. */
  selection: () => SheetRect;
  active: () => { row: number; col: number };
  /** The viewer's language: the plan reads header texts in it. */
  locale: () => OfficeLocale;
  /** Whether the file may be edited at all (no entry otherwise). */
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** A cell editor is open. */
  editing: () => boolean;
  saving: () => boolean;
  /** Shows a sheet once the host's tab list has the file's new sheets. */
  showSheet: (name: string) => Promise<void>;
  /** Opens the field panel on the new pivot. */
  openFields?: (sheet: string, name: string) => void;
  /** Words a refusal that has a code (`pivotRefusalText`), instead of the host's own text. */
  refusalText?: (key: PivotRefusalKey, params?: Record<string, string>) => string;
  /** `warn`: the notice is a warning. */
  notify: (key: PivotCreateNoticeKey, params?: Record<string, string | number>, warn?: boolean) => void;
}

export interface PivotCreate {
  state(): PivotCreateState;
  /** Calls `fn` after every change; returns the unsubscribe. */
  onChange(fn: (s: PivotCreateState) => void): () => void;
  /** Whether a create may run now (editable, not read-only, no editor open, no write saving). */
  canEdit(): boolean;
  /** Plans the block around the selection and opens the dialog. */
  open(): Promise<void>;
  /** The dialog's OK: closes it, creates the pivot and records its undo step; true when written. */
  confirm(choice: PivotChoice): Promise<boolean>;
  /** Closes the dialog without a write. */
  cancel(): void;
  /** The cell menu's entry on a pivot-capable file the owner can edit; none otherwise. */
  menu(): PivotCreateEntry[];
}

export function createPivotCreate(o: PivotCreateOptions): PivotCreate {
  let s: PivotCreateState = { dialog: null };
  let dialogAt: WritePlace | null = null;
  const listeners = new Set<(s: PivotCreateState) => void>();
  function setDialog(dialog: PivotCreateDialog | null) {
    s = { dialog };
    for (const fn of listeners) fn(s);
  }

  const creatable = () => o.hasFile() && pivotFormat(o.fileName());
  const canEdit = () => o.editable() && !o.readOnly() && !o.editing() && !o.saving();

  async function open() {
    const sheet = o.sheetName();
    if (busyNow(o)) o.notify("canvas_edit_busy_notice", undefined, true);
    if (!o.hasFile() || !sheet || !canEdit()) return;
    const a = o.active();
    const at = cellsPlace(o);
    const p = await o.transport.planSort(sheet, { ...o.selection() }, a.row, a.col, o.locale()).catch(() => null);
    if (!p || p.range.lastRow <= p.range.firstRow) return o.notify("canvas_pivot_create_nothing", undefined, true);
    if (!placeHolds(o, at)) return o.notify(placeLostKey(o, at), undefined, true);
    dialogAt = at;
    setDialog({ sheet, range: p.range, headers: p.headers.map((h) => h.trim()) });
  }

  async function confirm(choice: PivotChoice): Promise<boolean> {
    const d = s.dialog;
    setDialog(null);
    if (!d) return false;
    const lost = dialogAt && !placeHolds(o, dialogAt) ? placeLostKey(o, dialogAt) : null;
    if (lost || !canEdit()) {
      o.notify(lost ?? "canvas_edit_busy_notice", undefined, true);
      return false;
    }
    const input = pivotInput(d, choice);
    const refused = (message: string, info?: PivotRefusalInfo) => {
      const notice = pivotCreateRefusal(message);
      if (notice) o.notify("canvas_pivot_refused", { reason: o.refusalText ? pivotRefusalText("create", notice, info, o.refusalText) : notice }, true);
      return !!notice;
    };
    const send = () => o.writer.send((base) => o.transport.createPivot(input, base), undefined, refused);
    const res = await send();
    if (!res) return false;
    o.notify("canvas_pivot_created", { sheet: res.sheet });
    let revision = res.revisionId;
    let undone = false;
    if (revision) {
      o.writer.record({
        sheet: d.sheet,
        cells: [],
        wide: true,
        replay: async (side) => {
          undone = side === "before";
          if (side === "before") {
            const id = revision;
            const back = !!(id && (await o.writer.send((base) => o.transport.revertOwnerEdit(id, base))));
            if (back) await o.showSheet(d.sheet);
            return back;
          }
          const again = await send();
          if (again) revision = again.revisionId;
          return !!again;
        },
      });
    }
    if (res.sheet && res.sheet !== d.sheet) await o.showSheet(res.sheet);
    if (!undone && res.sheet && res.name) o.openFields?.(res.sheet, res.name);
    return true;
  }

  function menu(): PivotCreateEntry[] {
    if (!creatable() || !o.editable()) return [];
    return [{ id: "pivot-create", labelKey: "canvas_pivot_create", icon: "mdi:table-pivot", disabled: !canEdit(), run: () => void open() }];
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    canEdit,
    open,
    confirm,
    cancel: () => setDialog(null),
    menu,
  };
}
