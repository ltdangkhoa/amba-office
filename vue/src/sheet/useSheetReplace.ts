/**
 * Find and replace in the canvas grid. The find box stays the one search box: with the replace row
 * open its search goes through the host's `replaceFind` (the options decide what matches: match
 * case, entire cell, formulas or values, sheet or workbook), so the marks and Enter walk exactly the
 * cells "Replace" would change.
 *
 * "Replace" replaces the active cell when it is a match, then goes to the next match; "Replace all"
 * replaces every match as ONE write (at most `cap` cells per call, the host's safety bound; the
 * status says so when the cap is hit). Both are undone with one ⌘Z: undo reverts the revision, redo
 * replaces again. Ctrl+H / ⇧⌘H (or the toggle in the find bar) opens the row, Esc closes it.
 *
 * Without the host's `replaceFind` and `replace` the row does not open.
 *
 * The state machine lives in amba-office-render's headless `createCellReplace`; this composable
 * hands it the host's calls, adapts the find composable, words the status and mirrors the state into
 * Vue refs (the options as writable refs for v-model). It is the port of `CellReplaceBar` and the
 * shell's `replace` tool.
 */
import { computed, ref, shallowRef } from "vue";
import { createCellReplace, replaceScopeKey, type GridCell, type OfficeLocale } from "amba-office-render";
import type { ReplaceLookIn, ReplaceWithin } from "../find";
import type { SheetEditTransport, SheetFileInfo, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import type { useSheetFind } from "./useSheetFind";
import { fileMark, type SheetStructureEditor } from "./useSheetStructure";

export interface SheetReplaceOptions {
  editor: SheetStructureEditor;
  /** The host's reads and writes of the shown file. */
  edit: Pick<SheetEditTransport, "replaceFind" | "replace" | "revertOwnerEdit">;
  /** With `key`, a write that waited for an answer is refused once another file is shown. */
  file: Pick<SheetFileInfo, "has"> & Partial<Pick<SheetFileInfo, "key">>;
  find: () => ReturnType<typeof useSheetFind>;
  /** Cells one "Replace all" writes at most: the host's own cap, for the status. */
  cap?: number;
  sheetName: () => string | undefined;
  locale: () => OfficeLocale;
  active: () => GridCell;
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
}

export function useSheetReplace(o: SheetReplaceOptions) {
  /** The host can replace. The calls are looked up when they are needed. */
  const offered = () => !!o.edit.replaceFind && !!o.edit.replace;

  const core = createCellReplace({
    // They only run while `offered`, so the calls are there.
    transport: {
      replaceFind: (...at) => o.edit.replaceFind!(...at),
      replace: (...write) => o.edit.replace!(...write),
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    cap: o.cap,
    writer: { send: (call, shown, refused) => o.editor.send(call, shown, refused), record: o.editor.record },
    // The find composable, with its focus: `open` focuses the find box.
    find: () => {
      const f = o.find();
      return { query: () => f.query.value, matches: () => f.matches.value, refresh: f.refresh, next: f.next, prev: f.prev, open: () => f.open(), close: f.close };
    },
    hasFile: () => offered() && o.file.has(),
    sheetName: o.sheetName,
    fileMark: fileMark(o.file, o.editor),
    locale: o.locale,
    active: o.active,
    editable: () => offered() && o.editor.editable.value,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
  });
  // The core's state, mirrored: a new object after every change.
  const mirror = shallowRef(core.state());
  core.onChange((s) => (mirror.value = s));

  const open = computed(() => mirror.value.open);
  const replacement = computed({ get: () => mirror.value.replacement, set: (v: string) => core.setReplacement(v) });
  const matchCase = computed({ get: () => mirror.value.options.matchCase, set: (v: boolean) => core.setOptions({ matchCase: v }) });
  const entireCell = computed({ get: () => mirror.value.options.entireCell, set: (v: boolean) => core.setOptions({ entireCell: v }) });
  // Replace looks in formulas by default.
  const lookIn = computed({ get: (): ReplaceLookIn => mirror.value.options.lookIn, set: (v: ReplaceLookIn) => core.setOptions({ lookIn: v }) });
  const within = computed({ get: (): ReplaceWithin => mirror.value.options.within, set: (v: ReplaceWithin) => core.setOptions({ within: v }) });
  const status = computed(() => {
    const s = mirror.value.status;
    return s ? o.text(s.key, s.params) : "";
  });
  const total = computed(() => mirror.value.total);
  const input = ref<HTMLInputElement | null>(null);
  /** Changes with the options while the row is open: the find search starts again. */
  const key = computed(() => replaceScopeKey(mirror.value));

  /** Opens the row (and the find bar), when the host can replace. */
  const show = () => void (offered() && core.show());
  /** Keys in the replace box: Enter next, Shift+Enter previous, Esc closes. */
  const onKey = (e: KeyboardEvent, focusGrid: () => void) => void core.handleKey(e, focusGrid);

  return {
    open,
    replacement,
    matchCase,
    entireCell,
    lookIn,
    within,
    status,
    total,
    input,
    key,
    search: core.search,
    show,
    close: core.close,
    replaceOne: core.replaceOne,
    replaceAll: core.replaceAll,
    onKey,
    canEdit: core.canEdit,
  };
}

export type SheetReplace = ReturnType<typeof useSheetReplace>;
