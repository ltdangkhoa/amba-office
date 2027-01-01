/**
 * Conditional formats: the list of the toolbar (rules for the selection, "Manage rules", clearing) and the
 * state of `CondFormatDialog`, which shows the rules of the sheet or the form of one. One write
 * (`SheetEditTransport.editCondFormats`) and one undo step each. Without the host's calls there is no list.
 *
 * The rules live in amba-office-render's headless `createCondFormat`.
 */
import { condKindOf, createCondFormat, newCondDraft, rangeA1, type CellRect, type CondFormatChange, type CondRule, type CondType, type WritePlace } from "amba-office-render";
import { ref, shallowRef, watch } from "vue";
import { condMenu, type CondFormatPort } from "./cond-format/condFormat";
import type { SheetEditTransport, SheetFileInfo, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { fileMark, watchCells, type SheetStructureEditor } from "./useSheetStructure";

export interface SheetCondFormatOptions {
  editor: SheetStructureEditor;
  /** The host's calls of the shown file. */
  edit: Pick<SheetEditTransport, "condFormats" | "editCondFormats" | "revertOwnerEdit">;
  sheetName: () => string | undefined;
  file?: Partial<Pick<SheetFileInfo, "key">>;
  /** The selected ranges at their full extent, the one with the active cell first. */
  selections: () => readonly CellRect[];
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

export function useSheetCondFormat(o: SheetCondFormatOptions) {
  const mark = fileMark(o.file ?? {}, o.editor);
  const offered = () => !!o.edit.condFormats && !!o.edit.editCondFormats && o.editor.editable.value;
  const core = createCondFormat({
    // Both only run while `offered`, so the calls are there.
    transport: {
      condFormats: (sheet) => o.edit.condFormats!(sheet),
      editCondFormats: (...write) => o.edit.editCondFormats!(...write),
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    writer: o.editor,
    sheetName: o.sheetName,
    fileMark: mark,
    editable: offered,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
    notify: (key) => o.notify(key, undefined, true),
  });

  const view = ref<"rules" | "form" | null>(null);
  const rules = shallowRef<CondRule[] | null>(null);
  const failed = ref(false);
  const form = shallowRef<CondFormatPort["form"]["value"]>(null);
  /** The place that the rules were read for, or the form was opened at. */
  let at: WritePlace = core.here();
  /** The form was opened from the list and goes back to it. */
  let fromList = false;
  let asked = 0;

  const selected = () => o.selections().map(rangeA1).join(" ");

  async function read(): Promise<void> {
    const mine = ++asked;
    at = core.here();
    failed.value = false;
    try {
      const found = at.sheet ? await core.read(at.sheet) : [];
      if (mine === asked) rules.value = found;
    } catch {
      if (mine === asked) failed.value = true;
    }
  }
  function close(): void {
    asked++;
    view.value = null;
    form.value = null;
    rules.value = null;
  }
  async function manage(): Promise<void> {
    view.value = "rules";
    form.value = null;
    await read();
  }
  /** The form of `rule`, or of a new one for the selected cells. */
  function edit(rule: CondRule | null, type: CondType = "value"): void {
    fromList = view.value === "rules";
    if (!fromList) at = core.here();
    form.value = { rule, type, range: rule?.range ?? selected() };
    view.value = "form";
  }
  /** Writes a change of the list, which is then read again. */
  async function change(c: CondFormatChange): Promise<boolean> {
    const done = await core.run(c, at);
    if (view.value === "rules") await read();
    return done;
  }
  /** Writes what the form made and closes it; it stays when nothing was written. */
  async function save(c: CondFormatChange): Promise<void> {
    if (!(await core.run(c, at))) return;
    if (fromList) await manage();
    else close();
  }
  function back(): void {
    if (fromList) void manage();
    else close();
  }

  /** Runs an entry of the toolbar's list; false when `id` is not this one. */
  function runBar(id: string, value = ""): boolean {
    if (id !== "condFormat") return false;
    const [what, which] = value.split(":");
    if (what === "form") {
      view.value = null;
      edit(null, which as CondType);
    } else if (what === "add") void addAtOnce(which as CondType);
    else if (what === "manage") void manage();
    else if (what === "clear") void change(which === "sheet" ? { change: "clear" } : { change: "clear", range: selected() });
    return true;
  }
  /** A colour scale, data bars or icons with what a form starts with. */
  async function addAtOnce(type: CondType): Promise<void> {
    at = core.here();
    await core.run({ change: "add", range: selected(), rule: condKindOf(newCondDraft(type))!, stopIfTrue: false }, at);
  }

  // Of another sheet, or of cells that moved, the places are others.
  watch(o.sheetName, close);
  watchCells(o.editor, () => {
    if (view.value === "rules" && !o.editor.saving.value) void read();
  });

  const dialog: CondFormatPort = { view, rules, failed, form, edit, change, save, back, close };
  return { dialog, offered, canEdit: core.canEdit, menu: condMenu, runBar };
}

export type SheetCondFormat = ReturnType<typeof useSheetCondFormat>;
