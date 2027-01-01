/**
 * Hide and show rows and columns in the canvas grid, as Excel does: entries on the headers' menu,
 * ⌃9 and ⌃0 to hide the rows and columns of the selection, ⌃⇧9 and ⌃⇧0 to show them. One write
 * (`SheetEditTransport.hideLines`) and one undo step each. Without the host's `hideLines` there are
 * no entries and the keys are left alone.
 *
 * The rules live in amba-office-render's headless `createHideLines`.
 */
import type { Ref } from "vue";
import { createHideLines, type CellRect, type HideLinesMenuEntry, type SheetGeometry } from "amba-office-render";
import { modKey } from "../format-bar/formatBar";
import type { SheetEditTransport, SheetFileInfo, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { fileMark, type SheetStructureEditor } from "./useSheetStructure";

export interface SheetHideLinesOptions {
  editor: SheetStructureEditor;
  /** The host's writes of the shown file. */
  edit: Pick<SheetEditTransport, "hideLines" | "revertOwnerEdit">;
  geometry: Readonly<Ref<SheetGeometry | null>>;
  sheetName: () => string | undefined;
  file?: Partial<Pick<SheetFileInfo, "key">>;
  /** At its full extent: whole rows and columns are told by it. */
  selection: () => CellRect;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

export function useSheetHideLines(o: SheetHideLinesOptions) {
  const core = createHideLines({
    // Writes only run while `editable`, so the call is there.
    transport: { hideLines: (...write) => o.edit.hideLines!(...write), revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base) },
    writer: o.editor,
    geometry: () => o.geometry.value,
    sheetName: o.sheetName,
    fileMark: fileMark(o.file ?? {}, o.editor),
    selection: o.selection,
    editable: () => !!o.edit.hideLines && o.editor.editable.value,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
    notify: (key) => o.notify(key, undefined, true),
  });

  const shortcut = (e: HideLinesMenuEntry) => `${modKey() === "⌘" ? "⌃" : "Ctrl+"}${e.change.hidden ? "" : modKey() === "⌘" ? "⇧" : "Shift+"}${e.change.axis === "rows" ? "9" : "0"}`;

  /** The right-click items of selected rows or columns. */
  function menuItems(): SheetMenuItem[] {
    const off = !core.canEdit();
    const at = core.here();
    return core.menu().map((e) => ({
      id: e.id,
      label: o.text(e.labelKey, e.whatKey ? { what: o.text(e.whatKey, { n: e.n ?? 1 }) } : undefined),
      icon: e.icon,
      shortcut: shortcut(e),
      disabled: off || !!e.disabled,
      run: () => void core.run(e.change, at),
    }));
  }

  return { menuItems, handleKey: core.handleKey, run: core.run };
}

export type SheetHideLines = ReturnType<typeof useSheetHideLines>;
