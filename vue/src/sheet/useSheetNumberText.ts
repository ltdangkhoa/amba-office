/**
 * Numbers that are stored as text, as Excel treats them: the grid marks them with a green corner (the
 * shell's `numberTextMarks`), and the menu of a selection that holds one offers "Convert to number" and
 * "Ignore". One write (`SheetEditTransport.numberText`) and one undo step each. Without the host's
 * `numberText` there are no entries.
 *
 * The rules live in amba-office-render's headless `createNumberText`.
 */
import { createNumberText, type CellRect, type TileCell } from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { fileMark, type SheetStructureEditor } from "./useSheetStructure";

export interface SheetNumberTextOptions {
  editor: SheetStructureEditor;
  /** The host's writes of the shown file. */
  edit: Pick<SheetEditTransport, "numberText" | "revertOwnerEdit">;
  sheetName: () => string | undefined;
  file?: Partial<Pick<SheetFileInfo, "key">>;
  /** Whether the file can hold that they are ignored: an `.xlsx` or `.xlsm` does. Absent: yes. */
  canIgnore?: () => boolean;
  /** The selected ranges, clipped to the used cells. */
  ranges: () => readonly CellRect[];
  /** A loaded cell of the shown sheet (`grid.cellAt`). */
  cellAt: (row: number, col: number) => { cell: Pick<TileCell, "value" | "flags"> } | null;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

export function useSheetNumberText(o: SheetNumberTextOptions) {
  const core = createNumberText({
    // Writes only run while `editable`, so the call is there.
    transport: { numberText: (...write) => o.edit.numberText!(...write), revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base) },
    writer: o.editor,
    sheetName: o.sheetName,
    fileMark: fileMark(o.file ?? {}, o.editor),
    ranges: o.ranges,
    cellAt: (row, col) => o.cellAt(row, col)?.cell,
    canIgnore: o.canIgnore,
    editable: () => !!o.edit.numberText && o.editor.editable.value,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
    notify: (key) => o.notify(key, undefined, true),
  });

  /** The right-click items of a selection with a number stored as text. */
  function menuItems(): SheetMenuItem[] {
    const entries = core.menu();
    if (!entries.length) return [];
    const disabled = !core.canEdit();
    const at = core.here();
    const ranges = [...o.ranges()];
    return entries.map((e) => ({ id: e.id, label: o.text(e.labelKey), icon: e.icon, disabled, run: () => void core.run(e.action, ranges, at) }));
  }

  return { menuItems, run: core.run };
}

export type SheetNumberText = ReturnType<typeof useSheetNumberText>;
