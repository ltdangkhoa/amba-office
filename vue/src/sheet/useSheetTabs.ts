/**
 * The canvas grid's sheet tabs: the tab list read from the file (names, hidden
 * sheets, tab colours), Excel's sheet-name rules, and the owner's sheet changes (add, rename,
 * delete, duplicate, move, hide, unhide, tab colour) as one owner write each through the
 * editor's `send` (conflict reloads, busy turns the grid read-only), recorded as one undo
 * step: undo restores the revision snapshot, redo runs the change again.
 *
 * The host's `activeSheetIndex` indexes `names` (every sheet in file order, hidden ones
 * included); before the list has loaded, and for CSV/TSV, the host's parsed sheets stand in.
 *
 * The list, the rules and the changes live in amba-office-render's headless `createSheetTabs`
 * (`sheetNameProblem`, `SHEET_NAME_MAX`); this composable hands it the host's writes, watches the
 * file and mirrors the state into Vue refs. The bar is `SheetTabBar`; `sheetTabsPort` adapts the
 * model to it.
 */
import { computed, shallowRef, watch, type Ref } from "vue";
import { binarySaveRefusal, createSheetTabs, SHEET_NAME_MAX, sheetNameProblem, type ParsedSheet, type SheetTab } from "amba-office-render";
import type { HeldSheetName, SheetTabsPort } from "../sheet-tabs";
import type { SheetEditTransport, SheetFileInfo, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import type { SheetEditor } from "./useSheetEditor";
import { fileMark } from "./useSheetStructure";

export function useSheetTabs<S extends ParsedSheet>(o: {
  /** The grid's editor (read lazily: the tab list is set up before it). */
  editor: () => SheetEditor;
  /** The owner may change this file's sheets. */
  editable: () => boolean;
  /** The host's reads and writes of the shown file. */
  edit: Pick<SheetEditTransport, "sheetTabs" | "changeSheets" | "previewSheetDelete" | "revertOwnerEdit">;
  file: Pick<SheetFileInfo, "key" | "has" | "name">;
  /** The parsed sheets from the host. */
  parsed: () => S[];
  /** A sheet without content: the stand-in for one the host has not parsed yet. */
  emptySheet: (name: string) => S;
  /** The file's version on disk (a change reloads the list). */
  fileVersion: () => string | undefined;
  activeSheetIndex: Ref<number>;
  notify: (key: SheetTextKey, params?: SheetTextParams) => void;
}) {
  const core = createSheetTabs({
    transport: o.edit,
    writer: {
      send: (call, shown, refused) => o.editor().send(call, shown, refused),
      record: (step) => o.editor().record(step),
    },
    hasFile: () => o.file.has(),
    editable: o.editable,
    fileName: () => o.file.name(),
    parsed: o.parsed,
    activeSheet: () => o.activeSheetIndex.value,
    setActiveSheet: (i) => (o.activeSheetIndex.value = i),
    readOnly: () => o.editor().readOnly.value,
    editing: () => !!o.editor().editing.value,
    saving: () => o.editor().saving.value,
    notify: o.notify,
  });
  /** The name typed for a sheet that is not in the file: a host that closes the file asks for it. */
  const heldName = shallowRef<HeldSheetName | null>(null);
  const st = shallowRef(core.state());
  core.onChange((s) => (st.value = s));

  /** Reads the mirrored state first, so a computed follows the core (the parsed sheets and the index are Vue's own). */
  const tabs = computed<SheetTab[]>(() => {
    void st.value;
    return core.tabs();
  });
  const names = computed(() => tabs.value.map((t) => t.name));
  const visible = computed(() => tabs.value.filter((t) => t.state === "visible"));
  /** The sheets the owner may unhide: hidden ones, never "very hidden" (Excel's Unhide dialog). */
  const hidden = computed(() => tabs.value.filter((t) => t.state === "hidden"));
  /** The sheet list: visible and hidden sheets, never "very hidden". */
  const listed = computed(() => tabs.value.filter((t) => t.state !== "veryHidden"));
  /** The file uses "very hidden" (never written, listed or unhidden here). */
  const usesVeryHidden = computed(() => tabs.value.some((t) => t.state === "veryHidden"));
  const activeName = computed(() => names.value[o.activeSheetIndex.value] ?? names.value[0]);
  const canEdit = computed(() => core.canEdit());

  /** The parsed sheet for `name`, or an empty stand-in until the host re-parses the file. */
  function sheetOf(name: string | undefined): S | undefined {
    if (name === undefined) return o.parsed()[0];
    return o.parsed().find((s) => s.name === name) ?? o.emptySheet(name);
  }

  /** Other writers' changes the list read last already shows (`outsideChanges`). */
  const listSeen = shallowRef(0);
  /** The file the names belong to: while another one is read, they are still those of the one before. */
  const listOf = shallowRef<string | null>(null);
  watch(
    () => [o.file.key(), o.fileVersion()] as const,
    async ([key, version]) => {
      await core.load();
      if (o.file.key() !== key) return;
      listOf.value = key;
      if (o.fileVersion() === version) listSeen.value = o.editor().outsideChanges();
    },
    { immediate: true },
  );

  return {
    tabs,
    names,
    visible,
    hidden,
    listed,
    usesVeryHidden,
    activeName,
    canEdit,
    sheetOf,
    select: core.select,
    load: core.load,
    run: core.run,
    refErrorsIfDeleted: core.refErrorsIfDeleted,
    notify: o.notify,
    editable: o.editable,
    readOnly: () => o.editor().readOnly.value,
    position: core.position,
    neighbourPosition: core.neighbourPosition,
    add: core.add,
    insertBefore: core.insertBefore,
    /** Shift+F11 (insert before the active sheet); true when handled. */
    handleKey: (e: KeyboardEvent): boolean => core.handleKey(e),
    rename: core.rename,
    heldName,
    fileKey: () => o.file.key(),
    /** `names` are those of the file shown now. */
    namesRead: () => listOf.value === o.file.key(),
    /**
     * Which file the tabs were picked in (`fileMark`). No format says which sheet a name belongs to
     * after someone else wrote: a sheet's number in the file may be given out again. So the only
     * proof is that nobody else wrote. The version and the write are read to follow them. A tab
     * picked from a list that is older than such a change counts as picked before it.
     */
    sheetsMark: () => {
      void [o.fileVersion(), o.editor().saving.value];
      return `${fileMark(o.file, o.editor())()} ${listSeen.value}`;
    },
    remove: core.remove,
    duplicate: core.duplicate,
    move: core.move,
    hide: core.hide,
    unhide: core.unhide,
    setColor: core.setColor,
    /** Why hide/show or a tab colour is off for this binary workbook (it would refuse the save), or null. */
    off: core.off,
  };
}

export type SheetTabsModel = ReturnType<typeof useSheetTabs>;

type Translate = (key: SheetTextKey, params?: SheetTextParams) => string;

/**
 * The `SheetTabBar` port for the model: Excel's name rules and the binary-format
 * greying in the host's language, the "last visible sheet" notices, and the `.xls`/`.xlsb`
 * refusals of a delete, which the grid's notice shows (it offers the .xlsx copy).
 */
export function sheetTabsPort(m: SheetTabsModel, t: Translate): SheetTabsPort {
  return {
    ...m,
    insertAfter: (name) => m.run([{ kind: "add", after: name }], "sheet_added"),
    offReason: (edit) => {
      const off = m.off(edit);
      return off ? t(off.key, off.params) : undefined;
    },
    nameProblem: (name, others) => {
      const problem = sheetNameProblem(name, others);
      return problem ? t(problem) : null;
    },
    notice: (kind) => m.notify(kind === "deleteLast" ? "sheet_delete_last" : "sheet_hide_last"),
    takeRefusal: (refused) => {
      if (!binarySaveRefusal(refused)) return false;
      m.notify("canvas_xls_refused", { code: refused });
      return true;
    },
    holdName: (held) => (m.heldName.value = held),
    nameMax: SHEET_NAME_MAX,
  };
}
