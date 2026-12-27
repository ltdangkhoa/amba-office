/**
 * The field panel of a pivot table, docked beside the grid (`PivotFieldPanel`: the returned model is
 * its port). It opens from the cell menu inside a pivot and right after a create. Every change is
 * written after a short pause as one write and one undo step; "defer updates" holds changes until they
 * are applied. A refusal shows the reason and puts the panel back on the saved pivot. A change that
 * waited while someone else changed the file, or another one was shown, is refused with a notice; held
 * changes stay in the panel then, for the next update. While another write saves, a change waits for it.
 *
 * The panel's state, the pause and the write live in amba-office-render's headless
 * `createPivotFields`; this composable hands it the host's calls and mirrors the panel into Vue refs.
 * Without the host's `pivotPanel` and `editPivot` there is no entry and the panel does not open.
 */
import { computed, shallowRef } from "vue";
import { createPivotFields, pivotFieldModel, pivotRefusalText, type PivotInfo } from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { fileMark, type SheetStructureEditor } from "./useSheetStructure";

export interface SheetPivotFieldsOptions {
  editor: Pick<SheetStructureEditor, "send" | "record" | "hold" | "editable" | "readOnly" | "outsideChanges"> & Partial<Pick<SheetStructureEditor, "saving">>;
  /** The host's reads and writes of the shown file. */
  edit: Pick<SheetEditTransport, "pivotPanel" | "editPivot" | "revertOwnerEdit">;
  /** With `key`, a change that waited is not written into another file. */
  file: Pick<SheetFileInfo, "has"> & Partial<Pick<SheetFileInfo, "key">>;
  /** The pivot under the active cell, if any (`atActive` of `useSheetPivot`). */
  pivotAt: () => PivotInfo | null;
  /** Called after each written change (the list of pivots is stale). */
  changed?: () => void;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
  /** Pause before a change is written (default `PIVOT_FIELDS_DEBOUNCE_MS`). */
  debounceMs?: number;
}

type FieldModel = typeof pivotFieldModel;
/** The moves of the field panel. With a name of its own: declaration files cannot name a whole module of another package. */
export interface SheetPivotFieldModel extends FieldModel {}

export function useSheetPivotFields(o: SheetPivotFieldsOptions) {
  const offered = () => !!o.edit.pivotPanel && !!o.edit.editPivot;
  const core = createPivotFields({
    // Both only run while `offered`, so the calls are there.
    transport: {
      pivotPanel: (sheet, name) => o.edit.pivotPanel!(sheet, name),
      editPivot: (...write) => o.edit.editPivot!(...write),
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    writer: { send: (call, shown, refused) => o.editor.send(call, shown, refused), record: o.editor.record, hold: o.editor.hold },
    hasFile: () => offered() && o.file.has(),
    editable: () => offered() && o.editor.editable.value,
    readOnly: () => o.editor.readOnly.value,
    saving: () => !!o.editor.saving?.value,
    fileMark: fileMark(o.file, o.editor),
    pivotAt: o.pivotAt,
    changed: () => o.changed?.(),
    refusalText: o.text,
    notify: o.notify,
    debounceMs: o.debounceMs,
  });
  // The core's panel, mirrored: a new object after every change.
  const mirror = shallowRef(core.state());
  core.onChange((s) => (mirror.value = s));

  /** The cell menu's entry on a cell inside a pivot. */
  function menuItems(): SheetMenuItem[] {
    return core.menu().map((e) => ({ id: e.id, label: o.text(e.labelKey), icon: e.icon, run: e.run }));
  }

  return {
    /** The pivot as the host last read it, with the reason of one that cannot be changed in the host's words. */
    saved: computed(() => {
      const p = mirror.value.saved;
      return p?.notice && p.code ? { ...p, notice: pivotRefusalText("edit", p.notice, p, o.text) } : p;
    }),
    state: computed(() => mirror.value.state),
    deferred: computed(() => mirror.value.deferred),
    busy: computed(() => mirror.value.busy),
    open: core.open,
    close: core.close,
    change: core.change,
    apply: core.apply,
    setDeferred: core.setDeferred,
    model: pivotFieldModel as SheetPivotFieldModel,
    menuItems,
  };
}

export type SheetPivotFields = ReturnType<typeof useSheetPivotFields>;
