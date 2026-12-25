/**
 * Refreshing pivot tables on the sheet. The cell menu offers it inside a pivot (`menuItems`), a menu
 * of the host's for all pivots of the sheet (`fileAction`). A pivot the host cannot write exactly is
 * never half-refreshed: its entry is off with the reason, and a refusal shows it. Each refresh is one
 * write and one undo step.
 *
 * The list, the rules and the write live in amba-office-render's headless `createPivotRefresh`; this
 * composable hands it the host's calls, watches the file and mirrors the list into a Vue ref. Without
 * the host's `listPivots` and `refreshPivot` there are no entries.
 */
import { shallowRef, watch } from "vue";
import { createPivotRefresh, pivotMenuLabel, type GridCell, type PivotInfo } from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import type { SheetStructureEditor } from "./useSheetStructure";

export interface SheetPivotOptions {
  editor: SheetStructureEditor;
  /** The host's reads and writes of the shown file. */
  edit: Pick<SheetEditTransport, "listPivots" | "refreshPivot" | "revertOwnerEdit">;
  /** `name` says which formats have pivots. */
  file: Pick<SheetFileInfo, "has" | "name" | "key">;
  /** The version of the layout on screen: a new one reads the list again. */
  fileVersion: () => string | number | undefined;
  sheetName: () => string | undefined;
  active: () => GridCell;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

export function useSheetPivot(o: SheetPivotOptions) {
  const offered = () => !!o.edit.refreshPivot;
  const core = createPivotRefresh({
    // Both only run while their calls are there, looked up then.
    transport: {
      listPivots: () => o.edit.listPivots!(),
      refreshPivot: (...write) => o.edit.refreshPivot!(...write),
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    writer: { send: (call, shown, refused) => o.editor.send(call, shown, refused), record: o.editor.record },
    hasFile: () => !!o.edit.listPivots && o.file.has(),
    fileName: o.file.name,
    sheetName: o.sheetName,
    active: o.active,
    editable: () => offered() && o.editor.editable.value,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
    refusalText: o.text,
    notify: o.notify,
  });
  // The core's list, mirrored: a new array after every load.
  const pivots = shallowRef<readonly PivotInfo[]>(core.state().pivots);
  core.onChange((s) => (pivots.value = s.pivots));
  watch(() => [o.file.key(), o.fileVersion()], () => void core.load(), { immediate: true });

  /** The cell menu's entry on a cell inside a pivot. */
  function menuItems(): SheetMenuItem[] {
    if (!offered()) return [];
    return core.menu().map((e) => ({ id: e.id, label: pivotMenuLabel(o.text(e.labelKey), e.reason), icon: e.icon, disabled: e.disabled, run: e.run }));
  }

  /** "Refresh all pivots" of the sheet for a menu of the host's, or null when it has no pivot. */
  function fileAction(): { disabled: boolean; title: string; run: () => void } | null {
    const a = offered() ? core.fileAction() : null;
    return a && { disabled: a.disabled, title: a.reason ?? o.text(a.tipKey), run: a.run };
  }

  return { pivots, load: core.load, atActive: core.atActive, refresh: core.refresh, menuItems, fileAction };
}

export type SheetPivot = ReturnType<typeof useSheetPivot>;
