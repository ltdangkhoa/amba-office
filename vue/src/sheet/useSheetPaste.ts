/**
 * Paste into the canvas grid. ⌘V / Ctrl+V lets the native `paste` event fire (its `clipboardData`
 * holds Excel's or Sheets' HTML and the TSV text, without a permission prompt); ⌘⇧V / Ctrl+Shift+V
 * and the menu's "Paste values only" paste values only. When no `paste` event follows the key (or
 * from the menu), the grid's own copy pastes from memory while nothing else can have changed the
 * clipboard since (gridClipboardOwner); otherwise the async Clipboard API is read.
 *
 * The block lands at the selection's top-left, tiled over a selection that is an exact
 * multiple of it; the grid's own copy pastes its formulas shifted and its source formats.
 * One owner write (`SheetEditTransport.paste`) through the editor's `send` (version, conflict,
 * busy), one undo step: undo restores the revision snapshot, redo pastes again.
 *
 * Cut (⌘X): the grid's own copy (hidden rows included) plus a marching-ants mark on the source
 * (`cutMark`). The next paste of that copy in the same file moves the cells to the selection's
 * top-left like Excel's move: the host re-points every reference to them, carries their
 * formats, notes, links, whole tables and arrays, and empties the source in the same write; a
 * cut of part of a table or part of an array is refused with a notice. Esc, another
 * copy or another file cancels it, and so does a step that moves the cut cells (a row, column or
 * cells inserted or deleted, a sort, its undo), with a notice.
 *
 * The flow lives in amba-office-render's headless `createPasteFlow`; this composable hands
 * it the host's write, own-copy bookkeeping and the clipboard read, and mirrors the flow's state
 * into Vue refs.
 */
import { computed, shallowRef } from "vue";
import type { CellRect, OfficeLocale } from "amba-office-render";
import { createPasteFlow, readClipboardApi, type GridCopy } from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetOwnCopyPort, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import type { SheetEditor } from "./useSheetEditor";
import { fileMark, watchCells } from "./useSheetStructure";

export function useSheetPaste(o: {
  editor: SheetEditor;
  /** The host's writes of the shown file. */
  edit: Pick<SheetEditTransport, "paste" | "revertOwnerEdit">;
  /** With `key`, a paste that waited for the clipboard is refused once another file is shown. */
  file?: Partial<Pick<SheetFileInfo, "key">>;
  ownCopy: SheetOwnCopyPort;
  sheetName: () => string | undefined;
  locale: () => OfficeLocale;
  selection: () => CellRect;
  selectRect: (r: CellRect) => void;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
  /** The copy still being made (host ports' `copying`): a paste waits for it. */
  copying?: () => Promise<string | null> | null;
}) {
  const flow = createPasteFlow({
    transport: o.edit,
    writer: { send: o.editor.send, record: o.editor.record, hold: o.editor.hold },
    sheetName: o.sheetName,
    fileMark: fileMark(o.file ?? {}, o.editor),
    cellsMoved: o.editor.cellsMoved,
    locale: o.locale,
    selection: o.selection,
    selectRect: o.selectRect,
    notify: o.notify,
    canPaste: () => o.editor.editable.value && !o.editor.editing.value,
    readOnly: () => o.editor.readOnly.value,
    saving: () => o.editor.saving.value,
    isSameFile: (c) => o.ownCopy.isSameFile(c),
    readClipboard: () => readClipboardApi(typeof navigator !== "undefined" ? navigator.clipboard : undefined),
    copying: () => o.copying?.() ?? null,
    // A block pasted just below or right of a table grows it, its own undo step.
    tableExpandFor: (area) => o.editor.tables?.expandFor(area) ?? null,
  });
  // The flow's state, mirrored: a new object after every change.
  const state = shallowRef(flow.state());
  flow.onChange((s) => (state.value = s));
  watchCells(o.editor, flow.cellsChanged);
  const pasting = computed(() => state.value.pasting);
  /** The cut source, shown with marching ants until the paste or Esc. */
  const cutMark = computed(() => state.value.cutMark);

  const { canPaste, paste, handleKey, beginCut, markCut, cancelCut } = flow;
  /** The native `paste` event on the grid (not in the cell editor or an input). */
  const onPaste = (e: ClipboardEvent) => flow.onPaste(e);

  /** The grid's own copy (host ports' `copy`): remembered so a paste here recognises it. */
  function copied(c: Omit<GridCopy, "projectId" | "filePath" | "sheet"> & { sheet?: string }) {
    const sheet = c.sheet ?? o.sheetName();
    o.ownCopy.remember(sheet !== undefined ? { ...c, sheet } : null);
  }

  return { paste, handleKey, onPaste, copied, pasting, canPaste, cutMark, beginCut, markCut, cancelCut };
}
