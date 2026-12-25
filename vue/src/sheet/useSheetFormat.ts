/**
 * The format bar of the canvas grid: the state behind `OfficeFormatBar` for the selected cells.
 *
 * - Readout: the active cell's format, read by the host (`readCellFormat`) when the active cell,
 *   the sheet or the file version changes; an action patches it at once.
 * - Writes: one `format` write per action on the whole selection (every range of a ⌘-click
 *   selection), through the editor's `send` (conflict, busy and failure are handled there; the
 *   tiles reload). One undo step each: undo restores the revision snapshot, redo runs the action
 *   again.
 * - Format painter: arm it on a selection, then the next selection made with the pointer takes
 *   that selection's formats. A press outside the grid never does; another sheet or file lets it go.
 * - Keys: ⌘B, ⌘I, ⌘U, ⌘⇧! / # / $ / % (`formatKeyAction`).
 * - The Number menu's "other formats" entry: a dialog (`NumberFormatDialog`) where the user types a
 *   format code and sees the active cell under it (`customCode`, `previewCode`); applying writes
 *   the code like any other. Without `previewNumberFormat` the dialog shows no sample.
 *
 * Without the host's `readCellFormat` and `format` nothing is read, `visible` is false and the keys
 * do nothing.
 *
 * The rules live in amba-office-render's headless `createCellFormat`; this composable hands it the
 * host's calls and the window's pointer release for the painter, mirrors the state into Vue refs,
 * keeps the watch of the readout and builds the bar's controls.
 */
import { computed, getCurrentInstance, onBeforeUnmount, shallowRef, watch } from "vue";
import { createCellFormat, type CellRect, type GridCell, languageOf, numbersOf, type OfficeLocale, type SpreadsheetCellFormat } from "amba-office-render";
import { modKey, type FormatControl } from "../format-bar";
import { withShownSizes } from "../lib/shownSizes";
import { sheetFormatControls } from "./sheetFormatControls";
import type { SheetEditTransport, SheetFileInfo, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { fileMark, watchCells, type SheetStructureEditor } from "./useSheetStructure";

export interface SheetFormatOptions {
  editor: SheetStructureEditor;
  /** The host's reads and writes of the shown file. */
  edit: Pick<SheetEditTransport, "readCellFormat" | "previewNumberFormat" | "format" | "revertOwnerEdit">;
  file: Pick<SheetFileInfo, "has" | "key">;
  sheetName: () => string | undefined;
  locale: () => OfficeLocale;
  active: () => GridCell;
  selection: () => CellRect;
  /** Every selected range (⌘-click); absent: only `selection`. An action covers all of them. */
  selections?: () => CellRect[];
  fileVersion: () => string | undefined;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

export function useSheetFormat(o: SheetFormatOptions) {
  /** The calls are looked up when they are needed: a host may offer them for some formats only. */
  const editable = () => !!o.edit.readCellFormat && !!o.edit.format && o.editor.editable.value;

  const core = createCellFormat({
    // Reads and writes only run while `editable`, so both calls are there; no sample without a preview.
    transport: {
      readCellFormat: (...at) => o.edit.readCellFormat!(...at),
      format: (...write) => o.edit.format!(...write),
      previewNumberFormat: (...at) => (o.edit.previewNumberFormat ? o.edit.previewNumberFormat(...at) : Promise.reject(new Error("no preview"))),
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    writer: { send: (call, shown, refused) => o.editor.send(call, shown, refused), record: o.editor.record },
    hasFile: () => o.file.has(),
    sheetName: o.sheetName,
    fileMark: fileMark(o.file, o.editor),
    cellsMoved: o.editor.cellsMoved,
    locale: o.locale,
    active: o.active,
    selection: o.selection,
    selections: o.selections,
    editable,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
    notify: (k, p, warn) => o.notify(k, p, warn),
    // Only a press that began on the grid makes the selection the painter waits for: a release on
    // the bar, the sheet tabs or beside the grid leaves it armed and writes nothing.
    onPointerUp: (fn) => {
      let onGrid = false;
      const down = (e: PointerEvent) => {
        onGrid = !!(e.target instanceof Element && e.target.closest(".canvas-scroller"));
      };
      const up = () => {
        if (onGrid) fn();
        onGrid = false;
      };
      window.addEventListener("pointerdown", down, true);
      window.addEventListener("pointerup", up);
      return () => {
        window.removeEventListener("pointerdown", down, true);
        window.removeEventListener("pointerup", up);
      };
    },
  });
  // The core's state, mirrored: a new object after every change.
  const mirror = shallowRef(core.state());
  core.onChange((s) => (mirror.value = s));

  const format = computed<SpreadsheetCellFormat | null>(() => mirror.value.format);
  /** The painter's source selection while it is armed. */
  const painter = computed<CellRect | null>(() => mirror.value.painter);
  /** The "other formats" dialog: the code being typed, or null when closed. */
  const customCode = computed<string | null>(() => mirror.value.customCode);
  const visible = computed(() => core.visible());
  const disabled = computed(() => core.disabled());

  watch(() => [o.file.key(), o.sheetName(), o.active().row, o.active().col, o.fileVersion(), JSON.stringify(o.locale())], () => core.schedule(), { immediate: true });

  // The code dialog is about the selection of its sheet: with another sheet or file in view it closes.
  // The painter's source cells are on that sheet too: it lets go.
  watch([() => o.file.key(), o.sheetName], () => {
    core.closeCustom();
    core.disarm();
  });
  watchCells(o.editor, core.cellsChanged);

  const controls = computed<FormatControl[]>(() =>
    withShownSizes(sheetFormatControls(format.value, o.text, modKey(), languageOf(o.locale())), numbersOf(o.locale()).decimal).map((c) => (c.id === "painter" && c.kind === "button" ? { ...c, active: !!painter.value, dblValue: "lock" } : c)),
  );

  /** Format shortcuts on the grid; true when handled (the default is then prevented). */
  const handleKey = (e: KeyboardEvent): boolean => core.handleKey(e);

  if (getCurrentInstance()) onBeforeUnmount(() => core.dispose());

  return {
    format,
    controls,
    visible,
    disabled,
    painter,
    customCode,
    openCustom: core.openCustom,
    closeCustom: core.closeCustom,
    previewCode: core.previewCode,
    applyCustom: core.applyCustom,
    run: core.run,
    apply: core.apply,
    handleKey,
    refresh: core.refresh,
  };
}

export type SheetFormat = ReturnType<typeof useSheetFormat>;
