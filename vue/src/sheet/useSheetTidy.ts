/**
 * Cleaning the file: removes the empty formatted cells outside the data and the named styles no cell
 * uses. Offered only for a bloated workbook (the host's `tidyInfo`, which reads only), run only after
 * the person confirms the dialog (`SheetTidyDialog`), written as one owner edit with one undo step: undo
 * reverts the revision, redo cleans again with the same choice.
 *
 * The dialog shows two kinds of cells: those formatted like their row or column (always removed) and
 * those with a format of their own that draws nothing (removed only when ticked; ticked by default when
 * there are many). While it runs, `SheetTidyProgress` shows the host's phases (`progress`) and the
 * elapsed seconds; the host keeps the grid read-only meanwhile (`running`). A run is not cancelled.
 *
 * Without the host's `tidyInfo` and `tidy` it is never `offered`, nor on a file the host locks. While the
 * grid is read-only for a time (someone else writes the file) it is `disabled`. `ask` does nothing then.
 *
 * The state machine lives in amba-office-render's headless `createWorkbookTidy`; this composable hands
 * it the host's calls and mirrors the state into Vue refs.
 */
import { computed, onScopeDispose, shallowRef, watch } from "vue";
import { createWorkbookTidy } from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { fileMark, type SheetStructureEditor } from "./useSheetStructure";

export interface SheetTidyOptions {
  editor: Pick<SheetStructureEditor, "send" | "record" | "editable" | "readOnly" | "outsideChanges">;
  /** The host's reads and writes of the shown file. */
  edit: Pick<SheetEditTransport, "tidyInfo" | "tidy" | "revertOwnerEdit">;
  /** The name's extension says whether the file can be cleaned. */
  file: Pick<SheetFileInfo, "has" | "key" | "name">;
  sheetName: () => string | undefined;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

export function useSheetTidy(o: SheetTidyOptions) {
  const core = createWorkbookTidy({
    // They only run while `hasFile` holds, so the calls are there.
    transport: {
      tidyInfo: () => o.edit.tidyInfo!(),
      tidy: (base, own) => o.edit.tidy!(base, own),
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    writer: { send: (call, shown, refused) => o.editor.send(call, shown, refused), record: o.editor.record },
    hasFile: () => !!o.edit.tidyInfo && !!o.edit.tidy && o.file.has(),
    fileName: () => o.file.name(),
    sheetName: o.sheetName,
    fileMark: fileMark(o.file, o.editor),
    editable: () => o.editor.editable.value,
    readOnly: () => o.editor.readOnly.value,
    notify: o.notify,
  });
  const st = shallowRef(core.state());
  core.onChange((s) => (st.value = s));
  watch([() => o.file.key(), () => o.file.has()], () => void core.refresh(), { immediate: true });
  onScopeDispose(core.dispose);

  // Both read the mirrored state first, so a computed or template that calls them follows the core.
  const offered = () => (void st.value, core.offered());
  const counts = () => (void st.value, core.counts());
  const disabled = computed(() => o.editor.readOnly.value || st.value.running);

  /** The entry of a menu of the host's; none while the workbook has nothing to clean. */
  function menuItems(text: (key: SheetTextKey, params?: SheetTextParams) => string): SheetMenuItem[] {
    return offered() ? [{ id: "tidy-file", label: text("canvas_tidy"), icon: "mdi:broom", hint: text("canvas_tidy_tip", counts()), disabled: disabled.value, run: () => core.ask() }] : [];
  }

  return {
    info: computed(() => st.value.info),
    confirming: computed(() => st.value.confirming),
    /** Remove the empty cells with a format of their own too (the dialog's checkbox). */
    includeOwn: computed({ get: () => st.value.includeOwn, set: (v: boolean) => core.setIncludeOwn(v) }),
    running: computed(() => st.value.running),
    /** The host's current phase and the seconds since the run started. */
    phase: computed(() => st.value.phase),
    elapsed: computed(() => st.value.elapsed),
    /** The entry is greyed out: the grid is read-only, or a run is on. */
    disabled,
    offered,
    counts,
    menuItems,
    ask: core.ask,
    confirm: core.confirm,
    cancel: core.cancel,
    refresh: core.refresh,
    /** The host's progress of this file, in its own way of telling it; ignored while nothing runs. */
    progress: core.progress,
  };
}

export type SheetTidy = ReturnType<typeof useSheetTidy>;
