/**
 * Sort in the canvas grid. The host plans the block (`planSort`: the selection, or the current
 * region of the active cell, and whether its first row looks like headers) and sorts it as one
 * write (`sort`): whole rows move with their values, formulas and formats.
 *
 * Entry points: the right-click menu and the format bar (A→Z, Z→A on the active cell's column, and
 * "Sort…", a small dialog: columns, each with its order, "my data has headers"), and the filter's ▾ popover. One
 * undo step: undo restores the revision snapshot, redo sorts again. A refused range (merged cells
 * of other sizes, a table cut through, an array formula) shows its reason.
 *
 * Without the host's `planSort` and `sort` there are no entries and nothing runs.
 *
 * The rules live in amba-office-render's headless `createSortRange`; this composable hands it the
 * host's calls, asks the host for the texts and mirrors the dialog into a Vue ref (the port of
 * `SortDialog`). A quick sort keeps the grid busy while it plans, through the editor's writable
 * `saving`.
 */
import { computed, shallowRef, type Ref } from "vue";
import { createSortRange, type CellRect, type GridCell, type OfficeLocale } from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { fileMark, watchCells, type SheetStructureEditor } from "./useSheetStructure";

export interface SheetSortOptions {
  /** `saving` is written too: a quick sort is busy from the click on. */
  editor: Omit<SheetStructureEditor, "saving"> & { saving: Ref<boolean> };
  /** The host's reads and writes of the shown file. */
  edit: Pick<SheetEditTransport, "planSort" | "sort" | "sortLevels" | "readSortColors" | "revertOwnerEdit">;
  /** With `key`, a write that waited for an answer is refused once another file is shown. */
  file: Pick<SheetFileInfo, "has"> & Partial<Pick<SheetFileInfo, "key">>;
  sheetName: () => string | undefined;
  locale: () => OfficeLocale;
  selection: () => CellRect;
  active: () => GridCell;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

export function useSheetSort(o: SheetSortOptions) {
  /** The file can be sorted here. The calls are looked up when they are needed. */
  const offered = () => !!o.edit.planSort && !!o.edit.sort && o.editor.editable.value;

  const core = createSortRange({
    // Both only run while `offered`, so the calls are there.
    transport: {
      planSort: (...at) => o.edit.planSort!(...at),
      sort: (...write) => o.edit.sort!(...write),
      get sortLevels() {
        return o.edit.sortLevels?.bind(o.edit);
      },
      get readSortColors() {
        return o.edit.readSortColors?.bind(o.edit);
      },
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    writer: { send: (call, shown, refused) => o.editor.send(call, shown, refused), record: o.editor.record },
    sheetName: o.sheetName,
    fileMark: fileMark(o.file, o.editor),
    cellsMoved: o.editor.cellsMoved,
    locale: o.locale,
    selection: o.selection,
    active: o.active,
    hasFile: () => !!o.edit.planSort && o.file.has(),
    editable: offered,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
    setSaving: (v) => (o.editor.saving.value = v),
    notify: o.notify,
  });
  const state = shallowRef(core.state());
  core.onChange((s) => (state.value = s));
  watchCells(o.editor, core.cellsChanged);
  const dialog = computed(() => state.value.dialog);

  function menuItems(): SheetMenuItem[] {
    return core.menu().map((m) => ({ id: m.id, label: o.text(m.labelKey), icon: m.icon, disabled: m.disabled, run: m.run }));
  }

  return { dialog, plan: core.plan, run: core.run, quick: core.quick, custom: core.custom, colors: core.colors, confirm: core.confirm, cancel: core.cancel, refused: core.refused, menuItems, canEdit: core.canEdit, offered };
}

export type SheetSort = ReturnType<typeof useSheetSort>;
