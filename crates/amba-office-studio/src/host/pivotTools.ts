/** Pivot tables: refreshed, made from the selected cells, and changed in the panel of their fields. */
import { pivotFieldModel, type SheetTab } from "amba-office-render";
import { useSheetPivot, useSheetPivotCreate, useSheetPivotFields, type SheetPivotCreateOptions, type SheetPivotFieldsOptions, type SheetPivotOptions, type SheetShell } from "amba-office-vue/sheet";
import { computed, watch } from "vue";

type Place = SheetPivotOptions & Pick<SheetPivotCreateOptions, "edit" | "editor" | "selection" | "locale"> & Pick<SheetPivotFieldsOptions, "edit">;

/** `place`: what every tool of the editor is given. */
export function usePivotTools(shell: SheetShell<SheetTab>, place: Place) {
  const { sel } = shell;

  const pivot = useSheetPivot(place);
  const fields = useSheetPivotFields({ ...place, pivotAt: () => pivot.atActive(), changed: () => void pivot.load() });
  const create = useSheetPivotCreate({
    ...place,
    showSheet: async (name) => {
      await shell.tabs.load();
      shell.tabs.select(name);
    },
    openFields: (sheet, name) => void fields.open(sheet, name),
  });

  // The panel takes a part of the grid's width: the active cell comes back into view once the grid has its new size.
  watch(
    () => !!fields.state.value,
    () => requestAnimationFrame(() => requestAnimationFrame(() => shell.reveal(sel.active.value.row, sel.active.value.col))),
  );

  /** A change of the fields that is not in the file yet, and will be without another key. */
  function waits(): boolean {
    const { saved, state, deferred, busy } = fields;
    if (busy.value) return true;
    return !deferred.value && !!saved.value && !!state.value && !pivotFieldModel.sameState(state.value, pivotFieldModel.stateOf(saved.value));
  }

  /** The button that refreshes every pivot of the sheet; null on a sheet without one. */
  const refreshAll = computed(() => {
    // The action is worked out of a list that Vue does not see: this one is new after every load.
    void pivot.pivots.value;
    return pivot.fileAction();
  });

  const menuItems = () => [...pivot.menuItems(), ...fields.menuItems(), ...create.menuItems()];
  return { pivot, fields, create, waits, refreshAll, menuItems };
}
