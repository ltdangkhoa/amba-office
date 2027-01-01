/**
 * Hide and show whole rows and columns of a grid, headless, Excel-like:
 *
 * - the right-click entries on row or column headers: "hide" for the selected ones, and "unhide"
 *   when hidden ones are among them (`hideLinesMenu`, labels as keys for the host to translate).
 *   The first rows or columns of a sheet have no neighbour before them: they are shown again from
 *   the first visible one. On the whole sheet (the corner) both kinds are shown again, and hiding
 *   is greyed out;
 * - Ctrl+9 hides the rows of the selection and Ctrl+0 its columns, whatever its shape; with Shift
 *   they are shown again (`hideLinesKey`; ⌃ on a Mac too, ⌘0 stays the zoom's).
 *
 * Each is one owner write (`transport.hideLines`) with one undo step: undo reverts the revision,
 * redo writes again. Rows and columns come back with the size they had. Rows that a filter hides stay
 * hidden; a host that refuses to show those alone says "hidden by a filter" in its message, and the
 * person is told to clear the filter (`canvas_unhide_filtered`).
 */
import { busyNow } from "./busyNow.js";
import type { Axis } from "../grid/axis.js";
import type { CellRect } from "../grid/geometry.js";
import type { HideLinesTransport, StructureAxis } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";
import { SHEET_COLS, SHEET_ROWS, structureWhatKey, wholeOf, type StructureWhatKey } from "./structureEdit.js";
import { placeHolds, writePlace, type WritePlace } from "./writePlace.js";

/** `count` rows or columns from `at` (0-based), to hide or to show. */
export interface LinesChange {
  axis: StructureAxis;
  at: number;
  count: number;
  hidden: boolean;
}

/** The menu labels' keys. */
export type HideLinesMenuKey = "canvas_menu_hide" | "canvas_menu_unhide_rows" | "canvas_menu_unhide_cols";
/** The notices hiding reports (warnings). */
export type HideLinesNoticeKey = "canvas_edit_busy_notice" | "canvas_edit_conflict" | "canvas_unhide_filtered";

/** Whether the host refused to show rows because a filter hides them. */
export const isFilteredRowsRefusal = (message: string): boolean => /hidden by a filter/.test(message);

/** One right-click entry; the host translates `labelKey`, with `whatKey` and `n` as its `{what}`. */
export interface HideLinesMenuEntry {
  id: "hide-lines" | "show-rows" | "show-cols";
  labelKey: HideLinesMenuKey;
  whatKey?: StructureWhatKey;
  n?: number;
  icon: string;
  change: LinesChange;
  /** Hiding the whole sheet. */
  disabled?: boolean;
}

/** The axes of a sheet (a `SheetGeometry` fits). */
export interface LinesGeometry {
  rows: Axis;
  cols: Axis;
  lastRow: number;
  lastCol: number;
}

const spanOf = (r: CellRect, axis: StructureAxis): [number, number] => (axis === "rows" ? [r.firstRow, r.lastRow] : [r.firstCol, r.lastCol]);

/** What shows the hidden rows or columns of `r` again, or null when none is hidden there. */
export function showChange(r: CellRect, axis: StructureAxis, geo: LinesGeometry): LinesChange | null {
  const [first, last] = spanOf(r, axis);
  const lines = geo[axis];
  // Before the first visible one nothing can be selected.
  const from = first > 0 && lines.nextVisible(0) >= first ? 0 : Math.max(0, first);
  return lines.anyHidden(from, last) ? { axis, at: from, count: last - from + 1, hidden: false } : null;
}

const hideChange = (r: CellRect, axis: StructureAxis): LinesChange => {
  const [first, last] = spanOf(r, axis);
  return { axis, at: Math.max(0, first), count: last - Math.max(0, first) + 1, hidden: true };
};

/** Every row or every column: nothing of the sheet would be left to see. */
const everyLine = (c: LinesChange): boolean => c.at === 0 && c.count >= (c.axis === "rows" ? SHEET_ROWS : SHEET_COLS);

/** The entries for the selection `r`; none unless it is whole rows or whole columns. */
export function hideLinesMenu(r: CellRect, geo: LinesGeometry | null): HideLinesMenuEntry[] {
  const axis = geo && wholeOf(r, geo);
  if (!geo || !axis) return [];
  const hide = hideChange(r, axis);
  const out: HideLinesMenuEntry[] = [
    { id: "hide-lines", labelKey: "canvas_menu_hide", whatKey: structureWhatKey(axis, hide.count), n: hide.count, icon: "mdi:eye-off-outline", change: hide, ...(everyLine(hide) ? { disabled: true } : {}) },
  ];
  for (const a of everyLine(hide) ? (["rows", "cols"] as const) : [axis]) {
    const change = showChange(r, a, geo);
    if (change) out.push({ id: a === "rows" ? "show-rows" : "show-cols", labelKey: a === "rows" ? "canvas_menu_unhide_rows" : "canvas_menu_unhide_cols", icon: "mdi:eye-outline", change });
  }
  return out;
}

/** What a key press says (a `KeyboardEvent` fits). */
export type HideLinesKey = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey"> & { repeat?: boolean };

/** Ctrl+9 (rows) and Ctrl+0 (columns), with Shift to show them; null for any other key. */
export function hideLinesKey(e: HideLinesKey): { axis: StructureAxis; hidden: boolean } | null {
  if (!e.ctrlKey || e.metaKey || e.altKey) return null;
  // With Shift `key` is the sign above the digit.
  const digit = /^Digit([09])$/.exec(e.code)?.[1] ?? e.key;
  return digit === "9" || digit === "0" ? { axis: digit === "9" ? "rows" : "cols", hidden: !e.shiftKey } : null;
}

export interface HideLinesOptions {
  transport: HideLinesTransport;
  writer: EditWriter;
  /** The shown sheet's axes, null before a layout. */
  geometry: () => LinesGeometry | null;
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`). */
  fileMark?: () => string;
  selection: () => CellRect;
  /** Whether the file may be written at all. */
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** A cell editor is open. */
  editing: () => boolean;
  saving: () => boolean;
  notify: (key: HideLinesNoticeKey) => void;
}

export interface HideLines {
  /** Whether rows or columns may be hidden now. */
  canEdit(): boolean;
  /** The right-click entries for the selection; none when the file is not editable. */
  menu(): HideLinesMenuEntry[];
  /** The place of a command chosen now (`run`'s `at`, for a menu that stays open). */
  here(): WritePlace;
  /** Writes `c` on the shown sheet, or on the one of `at`, and records its undo step; true when written. */
  run(c: LinesChange, at?: WritePlace): Promise<boolean>;
  /** True when the key was one of these (the host then prevents the default). */
  handleKey(e: HideLinesKey): boolean;
}

export function createHideLines(o: HideLinesOptions): HideLines {
  const canEdit = () => o.editable() && !o.readOnly() && !o.editing();

  async function run(c: LinesChange, at?: WritePlace): Promise<boolean> {
    if (c.hidden && everyLine(c)) return false;
    if (at && !placeHolds(o, at)) {
      o.notify("canvas_edit_conflict");
      return false;
    }
    const sheet = at ? at.sheet : o.sheetName();
    if (!sheet || !canEdit() || o.saving()) {
      if (at || busyNow(o)) o.notify("canvas_edit_busy_notice");
      return false;
    }
    const filtered = (message: string) => {
      const yes = isFilteredRowsRefusal(message);
      if (yes) o.notify("canvas_unhide_filtered");
      return yes;
    };
    const send = () => o.writer.send((base) => o.transport.hideLines(sheet, c.axis, c.at, c.count, c.hidden, base), undefined, filtered);
    const res = await send();
    if (!res) return false;
    let revision = res.revisionId;
    if (revision) {
      o.writer.record({
        sheet,
        cells: [],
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

  function handleKey(e: HideLinesKey): boolean {
    if (!o.editable() || o.editing()) return false;
    const k = hideLinesKey(e);
    const geo = o.geometry();
    if (!k || !geo) return false;
    // A held key would hide what the selection holds again and again.
    if (e.repeat) return true;
    const change = k.hidden ? hideChange(o.selection(), k.axis) : showChange(o.selection(), k.axis, geo);
    if (change) void run(change);
    return true;
  }

  return {
    canEdit,
    menu: () => (o.editable() ? hideLinesMenu(o.selection(), o.geometry()) : []),
    here: () => writePlace(o),
    run,
    handleKey,
  };
}
