/**
 * "Create pivot from selection…". The cell menu plans the block around the selection (`planSort`: the
 * header row and the data) and opens a dialog of the header names (`PivotCreateDialog`). OK creates
 * the pivot as one write and shows its sheet; one undo takes the pivot, its sheet and its parts away
 * together. A refusal shows the reason.
 *
 * The rules live in amba-office-render's headless `createPivotCreate`; this composable hands it the
 * host's calls and mirrors the dialog into a Vue ref. Without the host's `planSort` and `createPivot`
 * there is no entry.
 */
import { computed, shallowRef } from "vue";
import { createPivotCreate, type CellRect, type GridCell, type OfficeLocale } from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { fileMark, type SheetStructureEditor } from "./useSheetStructure";

export interface SheetPivotCreateOptions {
  editor: SheetStructureEditor;
  /** The host's reads and writes of the shown file. */
  edit: Pick<SheetEditTransport, "planSort" | "createPivot" | "revertOwnerEdit">;
  /** `name` says which formats can hold pivots. */
  file: Pick<SheetFileInfo, "has" | "name" | "key">;
  sheetName: () => string | undefined;
  selection: () => CellRect;
  active: () => GridCell;
  locale: () => OfficeLocale;
  /** Shows a sheet once the tab list has the file's new sheets. */
  showSheet: (name: string) => Promise<void>;
  /** Opens the field panel on the new pivot (`useSheetPivotFields`). */
  openFields?: (sheet: string, name: string) => void;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

export function useSheetPivotCreate(o: SheetPivotCreateOptions) {
  const offered = () => !!o.edit.planSort && !!o.edit.createPivot;
  const core = createPivotCreate({
    // Both only run while `offered`, so the calls are there.
    transport: {
      planSort: (...at) => o.edit.planSort!(...at),
      createPivot: (...write) => o.edit.createPivot!(...write),
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    writer: { send: (call, shown, refused) => o.editor.send(call, shown, refused), record: o.editor.record },
    hasFile: o.file.has,
    fileName: o.file.name,
    sheetName: o.sheetName,
    fileMark: fileMark(o.file, o.editor),
    cellsMoved: o.editor.cellsMoved,
    selection: o.selection,
    active: o.active,
    locale: o.locale,
    editable: () => offered() && o.editor.editable.value,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
    showSheet: o.showSheet,
    openFields: (sheet, name) => o.openFields?.(sheet, name),
    refusalText: o.text,
    notify: o.notify,
  });
  const state = shallowRef(core.state());
  core.onChange((s) => (state.value = s));
  const dialog = computed(() => state.value.dialog);

  /** The cell menu's entry on a file that can hold pivots and may be edited. */
  function menuItems(): SheetMenuItem[] {
    return core.menu().map((e) => ({ id: e.id, label: o.text(e.labelKey), icon: e.icon, disabled: e.disabled, run: e.run }));
  }

  return { dialog, open: core.open, confirm: core.confirm, cancel: core.cancel, menuItems };
}

export type SheetPivotCreate = ReturnType<typeof useSheetPivotCreate>;
