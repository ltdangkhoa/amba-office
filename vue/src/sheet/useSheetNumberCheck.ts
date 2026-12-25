/**
 * The number check of the canvas grid: the cells whose stored value differs from a recalculation
 * (the host's `numberCheck`, which reads only) get corner marks with "stored → recalculated" on
 * hover and a bar (`SheetNumberCheckBar`): how many differ, next and previous, accept this cell or
 * all. The check runs again after every written version while the bar is open. Accepting
 * (`acceptRecalculated`) is one write on the grid's undo stack: ⌘Z puts the stored values back.
 *
 * Without the host's `numberCheck` and `acceptRecalculated` no file is `checkable`.
 *
 * The check, the walk and the accept live in amba-office-render's headless `createNumberCheck`;
 * this composable hands it the host's calls, watches the file, words the tips and mirrors the state
 * into Vue refs.
 */
import { computed, shallowRef, watch, type Ref } from "vue";
import {
  createNumberCheck,
  numberCheckCells,
  numberCheckPosition,
  numberCheckTipParams,
  type CellRect,
  type NumberCheckCell,
  type SheetGeometry,
  type ViewState,
} from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import type { SheetStructureEditor } from "./useSheetStructure";

export interface SheetNumberCheckOptions {
  editor: Omit<SheetStructureEditor, "editing">;
  /** The host's reads and writes of the shown file. */
  edit: Pick<SheetEditTransport, "numberCheck" | "acceptRecalculated" | "revertOwnerEdit">;
  /** The name's extension says whether the file can be checked. */
  file: Pick<SheetFileInfo, "has" | "key" | "name">;
  /** The version of the layout on screen: a new one checks again while the bar is open. */
  fileVersion: () => string | undefined;
  sheetNames: () => string[];
  sheetName: () => string | undefined;
  activeSheetIndex: Ref<number>;
  geometry: Readonly<Ref<SheetGeometry | null>>;
  view: Readonly<Ref<ViewState>>;
  selection: () => CellRect;
  /** Resolves once the grid shows the sheet it was switched to. */
  ready: () => Promise<void>;
  select: (row: number, col: number) => void;
  reveal: (row: number, col: number) => void;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

export function useSheetNumberCheck(o: SheetNumberCheckOptions) {
  const core = createNumberCheck({
    // They only run on a `checkable` file, so the calls are there.
    transport: {
      numberCheck: () => o.edit.numberCheck!(),
      acceptRecalculated: (...write) => o.edit.acceptRecalculated!(...write),
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    writer: { send: (call, shown, refused) => o.editor.send(call, shown, refused), record: o.editor.record },
    hasFile: () => !!o.edit.numberCheck && !!o.edit.acceptRecalculated && o.file.has(),
    fileName: () => o.file.name(),
    sheetNames: o.sheetNames,
    sheetName: o.sheetName,
    activeSheet: () => o.activeSheetIndex.value,
    showSheet: async (i) => {
      o.activeSheetIndex.value = i;
      await o.ready();
    },
    selection: o.selection,
    select: o.select,
    reveal: o.reveal,
    editable: () => o.editor.editable.value,
    readOnly: () => o.editor.readOnly.value,
    saving: () => o.editor.saving.value,
    notify: o.notify,
  });
  const st = shallowRef(core.state());
  core.onChange((s) => (st.value = s));

  watch(o.fileVersion, (v, was) => core.versionChanged(v, was));
  watch(() => o.file.key(), () => core.close());

  const cells = computed<NumberCheckCell[]>(() => numberCheckCells(st.value.result, o.sheetNames()));
  const count = computed(() => st.value.result?.diffTotal ?? 0);
  const unchecked = computed(() => st.value.result?.unchecked ?? 0);
  const disabled = computed(() => st.value.working || st.value.running || o.editor.saving.value || o.editor.readOnly.value || !o.editor.editable.value);
  const tip = (c: NumberCheckCell) => o.text("canvas_numcheck_tip", numberCheckTipParams(c));
  const marks = computed(() => (st.value.open ? core.marks(o.geometry.value, o.view.value, tip) : []));

  return {
    open: computed(() => st.value.open),
    running: computed(() => st.value.running),
    result: computed(() => st.value.result),
    cells,
    count,
    unchecked,
    marks,
    disabled,
    index: computed(() => numberCheckPosition(cells.value, o.sheetName(), o.selection(), st.value.cursor) + 1),
    checkable: core.checkable,
    run: core.run,
    close: core.close,
    next: core.next,
    prev: core.prev,
    accept: core.accept,
  };
}

export type SheetNumberCheck = ReturnType<typeof useSheetNumberCheck>;
