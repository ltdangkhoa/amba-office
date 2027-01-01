/**
 * Numbers that are stored as text, headless, Excel-like. The tile tells them (`isNumberText`) and the
 * painter marks them with a green corner. The right-click menu of a selection that holds one offers to
 * write them as numbers, or to ignore them: the file then says that they are meant so, and no
 * spreadsheet marks them.
 *
 * Each is one owner write (`transport.numberText`) over the whole selection, with one undo step.
 */
import { busyNow } from "./busyNow.js";
import type { CellRect } from "../grid/geometry.js";
import { isNumberText, type TileCell } from "../grid/tileCodec.js";
import type { NumberTextAction, NumberTextTransport } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";
import { placeHolds, writePlace, type WritePlace } from "./writePlace.js";

/** The menu labels' keys. */
export type NumberTextMenuKey = "canvas_menu_number_convert" | "canvas_menu_number_ignore";
/** The notices it reports (warnings). */
export type NumberTextNoticeKey = "canvas_edit_busy_notice" | "canvas_edit_conflict";

/** One right-click entry; the host translates `labelKey`. */
export interface NumberTextMenuEntry {
  id: "number-convert" | "number-ignore";
  labelKey: NumberTextMenuKey;
  icon: string;
  action: NumberTextAction;
}

/** Cells of a selection that are looked at for the menu. */
const LOOK = 2_000;

/** Whether one of the first cells of `ranges` that are loaded is a number stored as text. */
export function holdsNumberText(ranges: readonly CellRect[], cellAt: (row: number, col: number) => Pick<TileCell, "value" | "flags"> | null | undefined): boolean {
  let left = LOOK;
  for (const r of ranges) {
    for (let row = r.firstRow; row <= r.lastRow; row++) {
      for (let col = r.firstCol; col <= r.lastCol; col++) {
        if (left-- <= 0) return false;
        const cell = cellAt(row, col);
        if (cell && isNumberText(cell)) return true;
      }
    }
  }
  return false;
}

export interface NumberTextOptions {
  transport: NumberTextTransport;
  writer: EditWriter;
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`). */
  fileMark?: () => string;
  /** The selected ranges, the one with the active cell first. */
  ranges: () => readonly CellRect[];
  /** A loaded cell of the shown sheet. */
  cellAt: (row: number, col: number) => Pick<TileCell, "value" | "flags"> | null | undefined;
  /** Whether the file can hold that they are ignored (an `.xlsx` or `.xlsm`); absent: yes. */
  canIgnore?: () => boolean;
  /** Whether the file may be written at all. */
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** A cell editor is open. */
  editing: () => boolean;
  saving: () => boolean;
  notify: (key: NumberTextNoticeKey) => void;
}

export interface NumberTextEdit {
  /** Whether a change may be written now. */
  canEdit(): boolean;
  /** The right-click entries for the selection; none without a number stored as text in it. */
  menu(): NumberTextMenuEntry[];
  /** The place of a command chosen now (`run`'s `at`, for a menu that stays open). */
  here(): WritePlace;
  /** Does `action` for the selection, or for `ranges`, and records its undo step; true when written. */
  run(action: NumberTextAction, ranges?: readonly CellRect[], at?: WritePlace): Promise<boolean>;
}

export function createNumberText(o: NumberTextOptions): NumberTextEdit {
  const canEdit = () => o.editable() && !o.readOnly() && !o.editing();

  function menu(): NumberTextMenuEntry[] {
    if (!o.editable() || !holdsNumberText(o.ranges(), o.cellAt)) return [];
    const convert: NumberTextMenuEntry = { id: "number-convert", labelKey: "canvas_menu_number_convert", icon: "mdi:numeric", action: "convert" };
    const ignore: NumberTextMenuEntry = { id: "number-ignore", labelKey: "canvas_menu_number_ignore", icon: "mdi:eye-off-outline", action: "ignore" };
    return o.canIgnore?.() === false ? [convert] : [convert, ignore];
  }

  async function run(action: NumberTextAction, ranges: readonly CellRect[] = o.ranges(), at?: WritePlace): Promise<boolean> {
    if (at && !placeHolds(o, at)) {
      o.notify("canvas_edit_conflict");
      return false;
    }
    const sheet = at ? at.sheet : o.sheetName();
    if (!sheet || !canEdit() || o.saving()) {
      if (at || busyNow(o)) o.notify("canvas_edit_busy_notice");
      return false;
    }
    const areas = ranges.map(({ firstRow, firstCol, lastRow, lastCol }) => ({ firstRow, firstCol, lastRow, lastCol }));
    const send = () => o.writer.send((base) => o.transport.numberText(sheet, areas, action, base));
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

  return { canEdit, menu, here: () => writePlace(o), run };
}
