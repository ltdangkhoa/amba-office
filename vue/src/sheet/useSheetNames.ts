/**
 * Defined names: the list the file has (read again when the file changes), the state of `NameManagerDialog`, and the
 * name box, which shows the name of the selected cells, goes to a typed name or place, and gives the selected cells a
 * new name. Each change is one write (`SheetEditTransport.editName`) and one undo step. Without the host's calls
 * there are no names.
 */
import { canBeName, createDefinedNames, findName, nameOfCells, rangeA1, rectOf, typedPlace, type CellRect, type NameChange, type NameItem, type WritePlace } from "amba-office-render";
import { computed, ref, shallowRef, watch } from "vue";
import type { NameBoxPort } from "../formula-bar";
import type { NameManagerPort } from "./names/nameManager";
import type { SheetEditTransport, SheetFileInfo, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { quoteSheet } from "./useSheetDrawingLinkEdit";
import { fileMark, type SheetStructureEditor } from "./useSheetStructure";

export interface SheetNamesOptions {
  editor: SheetStructureEditor;
  /** The host's calls of the shown file. */
  edit: Pick<SheetEditTransport, "readNames" | "editName" | "revertOwnerEdit">;
  file: Pick<SheetFileInfo, "has" | "key">;
  /** The file is only shown: nobody asks for its names. */
  viewing?: boolean;
  sheetName: () => string | undefined;
  /** Every sheet of the file: a name can be local to one. */
  sheets: () => readonly string[];
  /** The version of the layout on screen: a new one reads the names again. */
  fileVersion: () => string | number | undefined;
  /** The selected ranges at their full extent, the one with the active cell first. */
  selections: () => readonly CellRect[];
  /** Shows cells of a sheet (null: this one) and selects them. */
  jump: (sheet: string | null, cells: CellRect) => void | Promise<void>;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

/** `cells` of `sheet` as a name keeps them: `=Data!$B$2:$B$13`. */
function fixedReference(sheet: string, cells: CellRect): string {
  const plain = /^[\p{L}_][\p{L}\p{N}_]*$/u.test(sheet) && canBeName(sheet);
  return `=${plain ? sheet : quoteSheet(sheet)}!${rangeA1(cells).replace(/([A-Z]+)(\d+)/g, "$$$1$$$2")}`;
}

export function useSheetNames(o: SheetNamesOptions) {
  const readable = () => !o.viewing && !!o.edit.readNames && o.file.has();
  const offered = () => readable() && !!o.edit.editName && o.editor.editable.value;
  const core = createDefinedNames({
    // They only run while `readable` or `offered`, so the calls are there.
    transport: {
      readNames: () => o.edit.readNames!(),
      editName: (...write) => o.edit.editName!(...write),
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    writer: o.editor,
    sheetName: o.sheetName,
    fileMark: fileMark(o.file, o.editor),
    editable: offered,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
    notify: (key) => o.notify(key, undefined, true),
  });

  const names = shallowRef<readonly NameItem[] | null>(null);
  const failed = ref(false);
  const list = () => names.value ?? [];
  let asked = 0;
  async function load(): Promise<void> {
    const mine = ++asked;
    try {
      const read = readable() ? await core.read() : [];
      if (mine !== asked) return;
      names.value = read;
      failed.value = false;
    } catch {
      // The list before stays: the file may only be busy, and its next version is read again.
      if (mine === asked) failed.value = true;
    }
  }

  // ─── The dialog ───
  const open = ref(false);
  let at: WritePlace = core.here();
  function show(): void {
    at = core.here();
    open.value = true;
    void load();
  }
  function close(): void {
    open.value = false;
  }
  async function change(to: NameChange, place?: WritePlace): Promise<boolean> {
    const done = await core.change(to, place);
    if (done) await load();
    return done;
  }
  /** The selected cells as a reference; empty for several ranges. */
  function selected(): string {
    const sheet = o.sheetName();
    const all = o.selections();
    return sheet && all.length === 1 ? fixedReference(sheet, all[0]) : "";
  }
  /** Shows the cells of a name; false when it has none. */
  function go(name: NameItem): boolean {
    const cells = name.target && rectOf(name.target.range);
    if (!name.target || !cells) return false;
    void o.jump(name.target.sheet, cells);
    return true;
  }

  watch(o.sheetName, close);
  watch(
    () => [o.file.key(), o.fileVersion()] as const,
    ([key, version], before) => {
      if (before && before[0] !== key) {
        asked++;
        names.value = null;
        close();
      }
      if (version !== undefined) void load();
    },
    { immediate: true },
  );

  const dialog: NameManagerPort = {
    open,
    names,
    failed,
    sheets: o.sheets,
    sheet: () => o.sheetName() ?? "",
    selected,
    change: async (to) => {
      const done = await change(to, at);
      if (done) at = core.here();
      return done;
    },
    go: (name) => void go(name),
    close,
  };

  // ─── The name box ───
  /** The names a formula of this sheet can use, once each. */
  const usable = computed(() => list().filter((n) => findName(list(), n.name, o.sheetName()) === n));
  const box: NameBoxPort = {
    shown: computed(() => {
      const all = o.selections();
      return all.length === 1 ? (nameOfCells(list(), o.sheetName(), rangeA1(all[0]))?.name ?? null) : null;
    }),
    names: computed(() => usable.value.filter((n) => n.target).map((n) => n.name)),
    go: (text) => {
      const place = typedPlace(text);
      if (place) {
        void o.jump(place.sheet, rectOf(place.range)!);
        return true;
      }
      const name = findName(list(), text, o.sheetName());
      if (name) {
        if (!go(name)) o.notify("canvas_name_no_cells", { name: name.name });
        return true;
      }
      const refersTo = selected();
      if (!canBeName(text) || !refersTo || !offered() || !names.value) return false;
      void change({ change: "add", name: text.trim(), sheet: null, refersTo, on: o.sheetName()! });
      return true;
    },
  };

  return { dialog, box, offered, canEdit: core.canEdit, show, names: usable };
}

export type SheetNames = ReturnType<typeof useSheetNames>;
