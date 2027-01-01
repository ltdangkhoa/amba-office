/**
 * Setting data validation: the state of `DataValidationDialog`, which shows the rule of the active cell and gives
 * the selected cells one. One write (`SheetEditTransport.setValidation`) and one undo step. Without the host's
 * calls it is not offered. What is typed into the cells is checked by `useSheetValidation`.
 */
import { createDataValidation, rangeA1, type CellRect, type DataRule, type WritePlace } from "amba-office-render";
import { ref, shallowRef, watch } from "vue";
import type { DataValidationPort, DataValidationStart } from "./data-validation/dataValidation";
import type { SheetEditTransport, SheetFileInfo, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { fileMark, type SheetStructureEditor } from "./useSheetStructure";

export interface SheetDataValidationOptions {
  editor: SheetStructureEditor;
  /** The host's calls of the shown file. */
  edit: Pick<SheetEditTransport, "readCellRule" | "setValidation" | "revertOwnerEdit">;
  sheetName: () => string | undefined;
  file?: Partial<Pick<SheetFileInfo, "key">>;
  active: () => { row: number; col: number };
  /** The selected ranges at their full extent, the one with the active cell first. */
  selections: () => readonly CellRect[];
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

export function useSheetDataValidation(o: SheetDataValidationOptions) {
  const offered = () => !!o.edit.readCellRule && !!o.edit.setValidation && o.editor.editable.value;
  const core = createDataValidation({
    // They only run while `offered`, so the calls are there.
    transport: {
      readCellRule: (...at) => o.edit.readCellRule!(...at),
      setValidation: (...write) => o.edit.setValidation!(...write),
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    writer: o.editor,
    sheetName: o.sheetName,
    fileMark: fileMark(o.file ?? {}, o.editor),
    editable: offered,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
    notify: (key) => o.notify(key, undefined, true),
  });

  const open = ref(false);
  const start = shallowRef<DataValidationStart | null>(null);
  const failed = ref(false);
  let at: WritePlace = core.here();
  let asked = 0;

  async function show(): Promise<void> {
    const mine = ++asked;
    at = core.here();
    const { row, col } = o.active();
    const range = o.selections().map(rangeA1).join(" ");
    open.value = true;
    start.value = null;
    failed.value = false;
    try {
      const found = at.sheet ? await core.read(at.sheet, row, col) : null;
      if (mine === asked) start.value = { found, range };
    } catch {
      if (mine === asked) failed.value = true;
    }
  }
  function close(): void {
    asked++;
    open.value = false;
    start.value = null;
  }
  async function save(range: string, rule: DataRule | null): Promise<void> {
    if (await core.set(range, rule, at)) close();
  }

  watch(o.sheetName, close);

  const dialog: DataValidationPort = { open, start, failed, save, close };
  return { dialog, offered, canEdit: core.canEdit, show };
}

export type SheetDataValidation = ReturnType<typeof useSheetDataValidation>;
