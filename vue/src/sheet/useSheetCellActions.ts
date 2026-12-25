/**
 * The cell menu's Clear contents, Comment and Link:
 *
 * - **Clear contents** (menu, and Delete on a selection of several cells): values and formulas of
 *   the selection go; formats, comments, links and validation stay.
 * - **Comment**: a note on the active cell (coloured corner, a popover on hover or selection), edited
 *   in a small box with its thread, a reply, and resolve or reopen.
 * - **Link** (menu, ⌘K): a web address or a place in the file on the active cell; ⌘-click or
 *   Ctrl-click follows it. A web address goes to the host (`openUrl`), a place to `jump`.
 *
 * Every save is one write and one undo step. The notes and links of the sheet are read again when the
 * file, its version or the sheet changes.
 *
 * The rules live in amba-office-render's headless `createCellActions`; this composable hands it the
 * host's calls and mirrors its state into Vue refs, for `NoteLayer`. Entries of the host's own on a
 * note go through `action` and come back in `onAction`.
 *
 * What the host cannot write is not shown: without `clearContents` there is no Clear contents, without
 * `readNotes` and `editNote` no Comment and Link; without `readNotes` no notes are shown at all.
 */
import { computed, getCurrentInstance, onBeforeUnmount, shallowRef, watch, type Ref } from "vue";
import { binaryEditOff, cellActionKey, createCellActions, noteCorners, notePopover, type CellActionTarget, type CellRect, type EditHistory, type GridCell, type CellWaiting, type SheetGeometry, type ViewState } from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { fileMark, type SheetStructureEditor } from "./useSheetStructure";

export interface SheetCellActionsOptions {
  /** With `cellsMoved` and `sheetNow` an open box follows its sheet when that is renamed, and is not written once its cell has moved. */
  editor: SheetStructureEditor & Pick<EditHistory, "cellsMoved" | "sheetNow"> & Partial<Pick<EditHistory, "baseVersion">>;
  /** The host's reads and writes of the shown file. */
  edit: Pick<SheetEditTransport, "readNotes" | "editNote" | "clearContents" | "revertOwnerEdit">;
  /** `name` says which formats have notes and what a binary save refuses. */
  file: Pick<SheetFileInfo, "has" | "name" | "key">;
  sheetName: () => string | undefined;
  selection: () => CellRect;
  /** Every selected range: Clear contents empties all of them. */
  selections?: () => CellRect[];
  active: () => GridCell;
  /** The version of the layout on screen: a new one reads the notes again. */
  fileVersion: () => string | number | undefined;
  geometry: Readonly<Ref<SheetGeometry | null>>;
  view: Readonly<Ref<ViewState>>;
  /** Selects a cell, on another sheet when `sheet` is given (a link to a place in the file). */
  jump: (sheet: string | null, row: number, col: number) => void | Promise<void>;
  /** Opens a web or mail address. The address comes from the file: the host checks it. */
  openUrl: (url: string) => void | Promise<void>;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
  /** An action of the host's own on a note (`action(id, comment)`). */
  onAction?: (id: string, target: CellActionTarget) => void;
}

export function useSheetCellActions(o: SheetCellActionsOptions) {
  const clears = () => !!o.edit.clearContents;
  const notesWritten = () => !!o.edit.readNotes && !!o.edit.editNote;

  const core = createCellActions({
    // Each only runs while its call is there; it is looked up then.
    transport: {
      readNotes: (sheet) => o.edit.readNotes!(sheet),
      editNote: (...write) => o.edit.editNote!(...write),
      clearContents: (...write) => o.edit.clearContents!(...write),
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    writer: { send: (call, shown, refused) => o.editor.send(call, shown, refused), record: o.editor.record },
    sheetName: o.sheetName,
    fileMark: fileMark(o.file, o.editor),
    names: o.editor,
    fileVersion: () => {
      // After an own write the layout shows the version before it for a moment.
      const v = o.editor.baseVersion?.() ?? o.fileVersion();
      return v === undefined ? undefined : String(v);
    },
    selection: o.selection,
    selections: o.selections,
    active: o.active,
    notesOn: () => !!o.edit.readNotes && o.file.has() && /\.(xlsx|xlsm|xlsb)$/i.test(o.file.name()),
    editable: () => o.editor.editable.value,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
    refusal: (edit) => binaryEditOff(o.file.name(), edit),
    jump: o.jump,
    openUrl: o.openUrl,
    notify: o.notify,
    onAction: o.onAction,
  });
  // The core's state, mirrored: a new object after every change.
  const state = shallowRef(core.state());
  core.onChange((s) => (state.value = s));

  const notes = computed(() => state.value.notes);
  const dialog = computed(() => state.value.dialog);

  watch(() => [o.file.key(), o.sheetName(), o.fileVersion()], () => void core.refresh(), { immediate: true });

  /** The corners of the notes on screen; `done` (muted) when resolved. */
  const corners = computed(() => noteCorners(o.geometry.value, o.view.value, state.value.notes));

  /** The note shown in a popover: under the pointer (`hovered`: its links take clicks), else on the selected cell. */
  const popover = computed(() => notePopover(o.geometry.value, o.view.value, state.value, !!o.editor.editing.value, o.active()));

  /** ⌘-click / Ctrl-click on the grid: follows the link under the pointer; true when it did. */
  function onClick(e: MouseEvent, at: { row: number; col: number } | null): boolean {
    if (!core.click(e, at)) return false;
    e.preventDefault();
    return true;
  }

  function menuItems(): SheetMenuItem[] {
    return core
      .menu()
      .filter((m) => (m.id === "clear-contents" ? clears() : notesWritten()))
      .map((m) => ({ id: m.id, label: o.text(m.labelKey), icon: m.icon, disabled: m.disabled, ...(m.id === "clear-contents" ? {} : { hint: m.off ? o.text(m.off.key, m.off.params) : undefined }), run: m.run }));
  }

  /** ⌘K opens the link box; Delete on a selection of several cells clears it. True when handled. */
  function handleKey(e: KeyboardEvent): boolean {
    const asked = cellActionKey(e, o.selections?.() ?? o.selection());
    if ((asked === "link" && !notesWritten()) || (asked === "clear" && !clears())) return false;
    if (!core.handleKey(e)) return false;
    e.preventDefault();
    return true;
  }

  /** What is typed in the boxes and not in the file; null while nothing was typed since the file was shown. */
  const waiting = shallowRef<CellWaiting[] | null>(null);
  core.onWaiting((list) => (waiting.value = list.length || waiting.value ? list : null));
  let key = o.file.key();
  watch(
    () => o.file.key(),
    (now) => {
      key = now;
      core.forget();
      waiting.value = null;
    },
  );
  /** What waits is looked at again, for the file that it was typed in only. */
  const check = () => {
    if (o.file.key() === key) core.check();
  };
  // Cells moved, a sheet was renamed, or the file has a new version: a host that keeps the text hears its place of now.
  watch(() => [o.editor.cellsMoved(), o.editor.saving.value, o.editor.outsideChanges?.(), o.fileVersion()], check);
  if (getCurrentInstance()) onBeforeUnmount(() => core.dispose());

  return {
    notes,
    dialog,
    popover,
    corners,
    commentAt: core.commentAt,
    linkAt: core.linkAt,
    openComment: () => void (notesWritten() && core.openComment()),
    openLinkBox: () => void (notesWritten() && core.openLinkBox()),
    /** The box's fields after every input (`NoteDialog`'s `typing`). */
    typing: core.typing,
    waiting,
    /** `waiting` read now: cells may have been moved since. */
    waitingNow: core.waiting,
    /** Text whose cell or note is another one now (`CellActions.onLost`): the host offers it to be copied. */
    onLost: core.onLost,
    restore: core.restore,
    check,
    saveComment: core.saveComment,
    sendReply: core.sendReply,
    setResolved: core.setResolved,
    deleteComment: core.deleteComment,
    saveLink: core.saveLink,
    removeLink: core.removeLink,
    close: core.close,
    clearContents: async () => clears() && core.clearContents(),
    /** Runs the host's own action `id` on a note (`onAction`). */
    action: core.action,
    onClick,
    setHover: core.setHover,
    menuItems,
    handleKey,
    refresh: core.refresh,
  };
}

export type SheetCellActions = ReturnType<typeof useSheetCellActions>;
