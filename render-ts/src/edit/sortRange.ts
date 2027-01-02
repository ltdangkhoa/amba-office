/**
 * Sort a range of a grid, headless, Excel-like. The host plans the block (`transport.planSort`:
 * the selection, or the current region of the active cell, and whether its first row looks like
 * headers) and sorts it as one owner write (`transport.sort`): whole rows move with their
 * values, formulas and formats.
 *
 * - A→Z / Z→A (`quick`) by the active cell's column over the planned block. Planning a long
 *   sheet takes a while, so the grid is marked as saving (`setSaving`) from the click on: an
 *   edit or an undo cannot land between the plan and the sort's write.
 * - "Sort…" (`custom`) opens a dialog on the planned block: columns with their order, "my data has
 *   headers"; `confirm` sorts with the choices. More than one column needs `transport.sortLevels`.
 *
 * One undo step: undo reverts the write's revision, redo sorts again. Without a revision no step
 * is kept. A refused range (merged cells of other sizes, a table cut through, an array formula)
 * shows its reason (`sortFilterRefusalKey`).
 *
 * Framework-free: the dialog is plain state announced through `onChange`; menu labels and
 * notices are keys for the host to translate.
 */
import type { OfficeLocale } from "./numberLocale.js";
import { busyNow } from "./busyNow.js";
import type { CellRect } from "../grid/geometry.js";
import type { SheetRange, SortColor, SortColors, SortKey, SortPlan, SortTransport } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";
import { cellsPlace, placeHolds, placeLostKey, type PlaceLostKey, type WritePlace } from "./writePlace.js";

/** One sort: the rows of `range` by `keyCol`, those equal in it by the columns of `then`; `header` keeps the first row in place. */
export interface SortSpec {
  range: SheetRange;
  keyCol: number;
  descending: boolean;
  /** `keyCol` goes by this colour instead of its values. */
  color?: SortColor;
  then?: readonly SortKey[];
  header: boolean;
}

/** What the "Sort…" dialog chooses. */
export type SortChoice = Omit<SortSpec, "range">;

/** The most columns a sort goes by, as in Excel. */
export const MAX_SORT_KEYS = 64;

/** The open "Sort…" dialog: the planned block and what each column's first-row cell shows. */
export interface SortDialog extends SortSpec {
  headers: string[];
  /** How many columns the sort may go by: 1 when the host sorts by one only. */
  maxKeys: number;
}

/** The keys of the host's sort and filter refusals. */
export type SortFilterRefusalKey =
  | "canvas_sort_refused_merged"
  | "canvas_sort_refused_table"
  | "canvas_sort_refused_array"
  | "canvas_sort_refused_empty"
  | "canvas_filter_refused_table"
  | "canvas_filter_refused_empty";

/**
 * The key of a refusal the host named in its message (`sort refused [merged]`,
 * `filter refused [table]`, anywhere in the message), or null.
 */
export function sortFilterRefusalKey(message: string): SortFilterRefusalKey | null {
  const m = /(sort|filter) refused \[(\w+)\]/.exec(message);
  if (!m) return null;
  if (m[1] === "filter") return m[2] === "table" ? "canvas_filter_refused_table" : m[2] === "empty" ? "canvas_filter_refused_empty" : null;
  switch (m[2]) {
    case "merged":
      return "canvas_sort_refused_merged";
    case "table":
      return "canvas_sort_refused_table";
    case "array":
      return "canvas_sort_refused_array";
    case "empty":
      return "canvas_sort_refused_empty";
    default:
      return null;
  }
}

/** The column a sort of `range` goes by: the active cell's, kept inside the block. */
export function sortKeyCol(range: SheetRange, activeCol: number): number {
  return Math.min(Math.max(activeCol, range.firstCol), range.lastCol);
}

/** The rows a sort moves (the header row stays). */
export function sortedRows(spec: Pick<SortSpec, "range" | "header">): number {
  return spec.range.lastRow - spec.range.firstRow + 1 - (spec.header ? 1 : 0);
}

/**
 * The notices the sort reports; `canvas_sorted` comes with `{ n }` (rows sorted), `canvas_sort_in_order`
 * when the host changed nothing in the file, the refusals with `warn`.
 */
export type SortNoticeKey = "canvas_sorted" | "canvas_sort_in_order" | "canvas_sort_nothing" | "canvas_edit_busy_notice" | PlaceLostKey | SortFilterRefusalKey;

/** The menu labels' keys. */
export type SortMenuKey = "canvas_sort_asc" | "canvas_sort_desc" | "canvas_sort_custom";

/** One right-click entry; the host translates `labelKey`. */
export interface SortMenuEntry {
  id: "sort-asc" | "sort-desc" | "sort-custom";
  labelKey: SortMenuKey;
  icon: string;
  disabled: boolean;
  run(): void;
}

export interface SortRangeState {
  readonly dialog: SortDialog | null;
}

export interface SortRangeOptions {
  transport: SortTransport;
  writer: EditWriter;
  /** The sheet shown. */
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`): a change refuses a write that waited. */
  fileMark?: () => string;
  /** How often this session moved cells of a sheet (`WritePlaceOptions.cellsMoved`). */
  cellsMoved?: (sheet: string) => number;
  /** The viewer's language: the plan reads header texts in it. */
  locale: () => OfficeLocale;
  /** The selection the plan starts from. */
  selection: () => CellRect;
  /** The active cell: its column is the sort key. */
  active: () => { row: number; col: number };
  /** Whether the host can reach the file now (a plan is made only then). Default: always. */
  hasFile?: () => boolean;
  /** Whether the file may be edited at all (no entries otherwise). */
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** A cell editor is open. */
  editing: () => boolean;
  /** A write is saving. */
  saving: () => boolean;
  /** Marks the grid as saving (`EditHistory.setSaving`) while a quick sort plans its block. */
  setSaving: (saving: boolean) => void;
  /** `warn`: the notice is a refusal. */
  notify: (key: SortNoticeKey, params?: Record<string, string | number>, warn?: boolean) => void;
}

export interface SortRange {
  state(): SortRangeState;
  /** Calls `fn` after every state change; returns the unsubscribe. */
  onChange(fn: (s: SortRangeState) => void): () => void;
  /** Whether a sort may run now (editable, not read-only, no editor open, no write saving). */
  canEdit(): boolean;
  /** Shows the reason of a refusal the host named; true when it was one (an `EditWriter` `refused`). */
  refused(message: string): boolean;
  /** The block a sort of the selection works on; null (with a notice when the plan failed) when there is none. */
  plan(): Promise<SortPlan | null>;
  /** Sorts as one write and records its undo step; true when written, or when the rows were in order. `at`: where the command was chosen, when that was earlier. */
  run(spec: SortSpec, at?: WritePlace): Promise<boolean>;
  /** A→Z (`descending` false) / Z→A by the active cell's column over the planned block. */
  quick(descending: boolean): Promise<boolean>;
  /** Opens the "Sort…" dialog on the planned block. */
  custom(): Promise<void>;
  /** The colours the open dialog's column `col` offers; null when the host sorts by none. */
  colors(col: number, header: boolean): Promise<SortColors | null>;
  /** The dialog's OK with its choices; the dialog closes. */
  confirm(choice: SortChoice): Promise<void>;
  /** Closes the dialog without a write. */
  cancel(): void;
  /** Cells moved, here or outside: a dialog whose range may lie elsewhere closes, with its notice. */
  cellsChanged(): void;
  /** The right-click entries; none when the file is not editable. */
  menu(): SortMenuEntry[];
}

export function createSortRange(o: SortRangeOptions): SortRange {
  let s: SortRangeState = { dialog: null };
  /** Where the open dialog's sort goes. */
  let dialogAt: WritePlace | undefined;
  const listeners = new Set<(s: SortRangeState) => void>();
  function setDialog(dialog: SortDialog | null) {
    s = { dialog };
    for (const fn of listeners) fn(s);
  }

  const hasFile = () => o.hasFile?.() ?? true;
  const canEdit = () => o.editable() && !o.readOnly() && !o.editing() && !o.saving();

  function refused(message: string): boolean {
    const key = sortFilterRefusalKey(message);
    if (key) o.notify(key, undefined, true);
    return !!key;
  }

  async function plan(): Promise<SortPlan | null> {
    const sheet = o.sheetName();
    if (!hasFile() || !sheet) return null;
    const a = o.active();
    let p: SortPlan | null;
    try {
      p = await o.transport.planSort(sheet, { ...o.selection() }, a.row, a.col, o.locale());
    } catch {
      p = null;
    }
    if (!p) o.notify("canvas_sort_nothing", undefined, true);
    return p;
  }

  async function run(spec: SortSpec, at?: WritePlace): Promise<boolean> {
    if (at && !placeHolds(o, at)) {
      o.notify(placeLostKey(o, at), undefined, true);
      return false;
    }
    const sheet = at ? at.sheet : o.sheetName();
    if (!sheet || !canEdit()) {
      if (at || busyNow(o)) o.notify("canvas_edit_busy_notice");
      return false;
    }
    let sentOn = "";
    const keys: SortKey[] = [{ col: spec.keyCol, descending: spec.descending, ...(spec.color ? { color: spec.color } : {}) }, ...(spec.then ?? [])];
    const several = keys.length > 1 || !!spec.color;
    if (several && !o.transport.sortLevels) return false;
    const call = (base: string) =>
      several ? o.transport.sortLevels!(sheet, spec.range, keys, spec.header, base) : o.transport.sort(sheet, spec.range, spec.keyCol, spec.descending, spec.header, base);
    const send = () => o.writer.send((base) => call((sentOn = base)), undefined, refused);
    const res = await send();
    if (!res) return false;
    // The version it was sent on: the rows were in order and nothing else had to change. (A missing
    // revision alone does not say so: a file without a history has none either.)
    if (res.fileVersion === sentOn) {
      o.notify("canvas_sort_in_order");
      return true;
    }
    o.notify("canvas_sorted", { n: sortedRows(spec) });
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
          const again = await send();
          if (again) revision = again.revisionId;
          return !!again;
        },
      });
    }
    return true;
  }

  async function quick(descending: boolean): Promise<boolean> {
    if (!canEdit()) {
      if (busyNow(o)) o.notify("canvas_edit_busy_notice");
      return false;
    }
    const at = cellsPlace(o);
    const col = o.active().col;
    // Busy from the click on, so nothing (an edit, an undo) slips in between the plan and the write.
    o.setSaving(true);
    let p: SortPlan | null;
    try {
      p = await plan();
    } finally {
      o.setSaving(false);
    }
    if (!p) return false;
    return run({ range: p.range, keyCol: sortKeyCol(p.range, col), descending, header: p.header }, at);
  }

  async function custom() {
    if (busyNow(o)) o.notify("canvas_edit_busy_notice");
    if (!canEdit()) return;
    const at = cellsPlace(o);
    const col = o.active().col;
    const p = await plan();
    if (!p) return;
    if (!placeHolds(o, at)) return o.notify(placeLostKey(o, at), undefined, true);
    dialogAt = at;
    setDialog({ range: p.range, keyCol: sortKeyCol(p.range, col), descending: false, header: p.header, headers: p.headers, maxKeys: maxKeys(p.range) });
  }

  /** A column counts once by its values, and once more for each of its colours. */
  function maxKeys(range: SheetRange): number {
    if (!o.transport.sortLevels) return 1;
    return o.transport.readSortColors ? MAX_SORT_KEYS : Math.min(MAX_SORT_KEYS, range.lastCol - range.firstCol + 1);
  }

  async function colors(col: number, header: boolean): Promise<SortColors | null> {
    const d = s.dialog;
    const sheet = dialogAt?.sheet;
    if (!d || !sheet || !o.transport.sortLevels || !o.transport.readSortColors) return null;
    return o.transport.readSortColors(sheet, d.range, header, col).catch(() => null);
  }

  async function confirm(choice: SortChoice) {
    const d = s.dialog;
    if (d) setDialog(null);
    if (d) await run({ range: d.range, ...choice }, dialogAt);
  }

  /** The open dialog names a range: it closes once the range may lie elsewhere. */
  function cellsChanged() {
    if (!s.dialog || !dialogAt || placeHolds(o, dialogAt)) return;
    setDialog(null);
    o.notify(placeLostKey(o, dialogAt), undefined, true);
  }

  function menu(): SortMenuEntry[] {
    if (!o.editable()) return [];
    const disabled = !canEdit();
    return [
      { id: "sort-asc", labelKey: "canvas_sort_asc", icon: "mdi:sort-alphabetical-ascending", disabled, run: () => void quick(false) },
      { id: "sort-desc", labelKey: "canvas_sort_desc", icon: "mdi:sort-alphabetical-descending", disabled, run: () => void quick(true) },
      { id: "sort-custom", labelKey: "canvas_sort_custom", icon: "mdi:sort", disabled, run: () => void custom() },
    ];
  }

  return {
    state: () => s,
    onChange(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    canEdit,
    refused,
    plan,
    run,
    quick,
    custom,
    colors,
    confirm,
    cellsChanged,
    cancel() {
      if (s.dialog) setDialog(null);
    },
    menu,
  };
}
