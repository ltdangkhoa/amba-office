/**
 * Insert and delete whole rows and columns, and cells, in the canvas grid, as Excel does:
 *
 * - the right-click menu: on row headers "Insert row above/below" and "Delete row(s)", on
 *   column headers "Insert column left/right" and "Delete column(s)", on cells all six; the
 *   count is the selection's rows or columns;
 * - ⌘⇧= / Ctrl+Shift+= (or Ctrl++) inserts, ⌘- / Ctrl+- deletes: at once when whole rows or
 *   columns are selected, else Excel's dialog: shift cells right/down (insert) or left/up
 *   (delete), entire row, entire column; on cells the menu's "Insert cells…" / "Delete cells…"
 *   open it too.
 *
 * On the whole sheet (the corner) the inserts are greyed out and ⌘⇧= does nothing; Delete (menu or
 * ⌘-) clears the sheet in one write, and the grid reloads its layout, tiles and drawings
 * (pictures, charts and tables may be gone).
 *
 * One write through the editor's `send`; the grid reloads its layout and tiles; the selection
 * keeps its rows/columns, as in Excel. One undo step: undo restores the revision snapshot, redo
 * runs the change again.
 *
 * The rules live in amba-office-render's headless `createStructureEdit`; this composable hands it
 * the host's writes, asks the host for the texts, and keeps the dialog in a Vue ref (the v-model
 * of `StructureDialog` writes its choice).
 */
import { computed, ref, watch, type Ref } from "vue";
import {
  SHEET_ROWS,
  createStructureEdit,
  sheetInsertAllowed,
  structureWhatKey,
  wholeOf,
  type CellRect,
  type EditWriter,
  type SheetGeometry,
  type StructureAction,
  type StructureAxis,
  type StructureChange,
  type StructureChoice,
  type StructureTransport,
} from "amba-office-render";
import type { CellMenuLabels } from "../context-menu";
import type { SheetFileInfo, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";

/** What the sheet editor's model gives the structure edits. */
export interface SheetStructureEditor extends EditWriter {
  editable: Readonly<Ref<boolean>>;
  readOnly: Readonly<Ref<boolean>>;
  /** The open cell editor, null without one. */
  editing: Readonly<Ref<unknown>>;
  saving: Readonly<Ref<boolean>>;
  /** How often someone else changed the file (`useSheetEditor`): a write that waited for an answer is refused after one. */
  outsideChanges?: () => number;
  /** How often this session moved cells of a sheet, absent: of any (`useSheetEditor`): what points at them is then let go. */
  cellsMoved?: (sheet?: string, cells?: CellRect) => number;
}

/** The headless parts' `fileMark`: another value once another file is shown or someone else wrote it. */
export const fileMark = (file: Partial<Pick<SheetFileInfo, "key">>, editor: Pick<SheetStructureEditor, "outsideChanges">) => (): string =>
  JSON.stringify([file.key?.() ?? "", editor.outsideChanges?.() ?? 0]);

/** Calls `fn` when cells may have moved, by this session or someone else: what points at cells checks its place then. */
export function watchCells(editor: Pick<SheetStructureEditor, "cellsMoved" | "outsideChanges" | "saving">, fn: () => void): void {
  watch(() => [editor.cellsMoved?.(), editor.saving.value, editor.outsideChanges?.()], fn);
}

export function useSheetStructure(o: {
  editor: SheetStructureEditor;
  /** The host's writes of the shown file. Without `shiftCells` the dialog offers whole rows and columns only. */
  edit: StructureTransport;
  geometry: Readonly<Ref<SheetGeometry | null>>;
  sheetName: () => string | undefined;
  /** With `key`, the dialog closes when another file is shown. */
  file?: Partial<Pick<SheetFileInfo, "key">>;
  /** At its full extent: whole rows and columns are told by it. */
  selection: () => CellRect;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}) {
  const what = (axis: StructureAxis, n: number) => o.text(structureWhatKey(axis, n), { n });

  const core = createStructureEdit({
    transport: o.edit,
    writer: o.editor,
    geometry: () => o.geometry.value,
    sheetName: o.sheetName,
    fileMark: fileMark(o.file ?? {}, o.editor),
    selection: o.selection,
    editable: () => o.editor.editable.value,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
    notify: (key, c, cells) => {
      if (key.startsWith("canvas_shift_refused_") || key === "canvas_edit_conflict") return o.notify(key, undefined, true);
      if (cells) {
        const r = cells.range;
        return o.notify(key, { count: (r.lastRow - r.firstRow + 1) * (r.lastCol - r.firstCol + 1) });
      }
      // Delete on the whole sheet clears it (every row, one write): Excel's own wording.
      if (key === "canvas_deleted" && c && c.axis === "rows" && c.at === 0 && c.count >= SHEET_ROWS) return o.notify("canvas_sheet_cleared");
      o.notify(key, c ? { what: what(c.axis, c.count) } : undefined);
    },
  });

  /** The open Insert / Delete dialog (its v-model writes `choice`). */
  const dialog = ref<{ action: StructureAction; choice: StructureChoice } | null>(null);
  core.onChange((s) => (dialog.value = s.dialog ? { ...s.dialog } : null));
  // It is about the selection of its sheet: with another sheet or file in view it closes.
  watch([o.sheetName, () => o.file?.key?.()], () => core.cancel());
  /** The dialog's options in Excel's order, with their label keys. */
  const dialogOptions = computed(() => (dialog.value ? core.dialogOptions() : []));

  /** Right-click items for the selection (whole rows, whole columns, or cells). */
  function menuItems(): SheetMenuItem[] {
    const disabled = !core.canEdit();
    // The entries are about this sheet's selection, however long the menu stays open.
    const at = core.here();
    // An entry the core flags (an insert on the whole sheet) is greyed out, never run.
    const items: SheetMenuItem[] = core.menu().map((e) => ({
      id: e.id,
      label: o.text(e.labelKey, { what: o.text(e.whatKey, { n: e.n }) }),
      icon: e.icon,
      disabled: disabled || !!e.disabled,
      run: () => (e.disabled ? undefined : void core.run(e.change, at)),
    }));
    // Cells (not whole rows or columns): Excel's "Insert…" / "Delete…" with the shift dialog.
    if (items.length && !wholeOf(o.selection(), o.geometry.value)) {
      const insertOff = disabled || !sheetInsertAllowed(o.selection());
      items.push(
        { id: "insert-cells", label: o.text("canvas_menu_insert_cells"), icon: "mdi:table-plus", disabled: insertOff, run: () => core.openDialog("insert") },
        { id: "delete-cells", label: o.text("canvas_menu_delete_cells"), icon: "mdi:table-minus", disabled, run: () => core.openDialog("delete") },
      );
    }
    return items;
  }

  /** ⌘⇧= / ⌘- on the grid; true when handled (the default is then to be prevented). */
  const handleKey = (e: KeyboardEvent): boolean => core.handleKey(e);

  /** The dialog's OK: the chosen shift, or entire rows or columns of the selection. */
  async function confirm() {
    await core.confirm(dialog.value?.choice);
  }

  return { dialog, dialogOptions, menuItems, handleKey, run: (c: StructureChange) => core.run(c), confirm, cancel: () => core.cancel() };
}

/** The names of `groupCellMenu`'s submenus in the host's words. */
export function cellMenuLabels(text: (key: SheetTextKey) => string): CellMenuLabels {
  return {
    pasteSpecial: text("ctx_menu_paste_special"),
    insert: text("ctx_menu_insert"),
    delete: text("ctx_menu_delete"),
    sortFilter: text("ctx_menu_sort_filter"),
    freeze: text("ctx_menu_view"),
    format: text("ctx_menu_format"),
    more: text("ctx_menu_more"),
    numberFormat: text("ctx_menu_number_format"),
  };
}
