/**
 * Freeze panes in the canvas grid. The right-click items freeze above and left of the active cell,
 * the first row or the first column, or unfreeze. Each is one write (`SheetEditTransport.freeze`)
 * with an undo step. A file the grid cannot write (read-only, a CSV, someone else writing it) gets
 * the freeze in the view only, and the notice says so; that view-only choice lasts until the file
 * is closed and is dropped once the file itself is written. Frozen rows and columns already in a
 * file render without any of this (`SheetGeometry`).
 *
 * Without the host's `freeze` the menu has no freeze items.
 *
 * The rules and state live in amba-office-render's headless `createFreezePanes` and
 * `createFrozenView`; this composable hands them the host's writes, asks the host for the texts and
 * mirrors the view-only choices into a Vue ref.
 */
import { shallowRef } from "vue";
import { createFreezePanes, createFrozenView, viewOnlyFreeze, type FrozenSplit, type GridCell } from "amba-office-render";
import type { SheetEditTransport, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import type { SheetStructureEditor } from "./useSheetStructure";

/**
 * The freeze the user chose for this view only, per sheet (`null`: unfrozen). Made before the
 * grid, which reads it (`frozenView`); `useSheetFreeze` writes it.
 */
export function useSheetFrozenView(sheetName: () => string | undefined) {
  const core = createFrozenView(sheetName);
  // The core's state, mirrored: a new object after every change.
  const mirror = shallowRef(core.state());
  core.onChange((s) => (mirror.value = s));
  /** The view-only choice for the sheet; `undefined`: the freeze the file has. */
  function frozenView(): FrozenSplit | null | undefined {
    return viewOnlyFreeze(mirror.value, sheetName());
  }
  return { frozenView, set: core.set, drop: core.drop, forget: core.forget };
}

export type SheetFrozenView = ReturnType<typeof useSheetFrozenView>;

export interface SheetFreezeOptions {
  view: SheetFrozenView;
  editor: SheetStructureEditor;
  /** The host's writes of the shown file. */
  edit: Pick<SheetEditTransport, "freeze" | "revertOwnerEdit">;
  sheetName: () => string | undefined;
  active: () => GridCell;
  /** The freeze the file has (the shown layout's), or null. */
  fileFrozen: () => FrozenSplit | null;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

export function useSheetFreeze(o: SheetFreezeOptions) {
  const core = createFreezePanes({
    // Writes only run while `editable`, so the call is there.
    transport: { freeze: (...write) => o.edit.freeze!(...write), revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base) },
    writer: { send: (call, shown, refused) => o.editor.send(call, shown, refused), record: o.editor.record },
    view: o.view,
    sheetName: o.sheetName,
    active: o.active,
    fileFrozen: o.fileFrozen,
    editable: () => !!o.edit.freeze && o.editor.editable.value,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
    notify: (key, warn) => o.notify(key, undefined, warn),
  });

  /** The right-click items for the active cell. */
  function menuItems(): SheetMenuItem[] {
    if (!o.edit.freeze) return [];
    return core.menu().map((e) => ({ id: e.id, label: o.text(e.labelKey), icon: e.icon, ...(e.disabled === undefined ? {} : { disabled: e.disabled }), run: () => void core.run(e.action) }));
  }

  return {
    current: core.current,
    apply: core.apply,
    freezeAtActive: core.freezeAtActive,
    freezeFirstRow: core.freezeFirstRow,
    freezeFirstCol: core.freezeFirstCol,
    unfreeze: core.unfreeze,
    menuItems,
  };
}

export type SheetFreeze = ReturnType<typeof useSheetFreeze>;
