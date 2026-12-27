/** One file in the assembled editor over a Rust side that is not there, for the specs of the page. */
import { mount, type VueWrapper } from "@vue/test-utils";
import { goesOn, type SheetTab } from "amba-office-render";
import { useSheetFrozenView, useSheetShell, type SheetShell } from "amba-office-vue/sheet";
import { afterEach, beforeEach, vi } from "vitest";
import { defineComponent, h, reactive, ref, watch } from "vue";
import type { CellInput } from "./commands";
import type { OpenFile } from "./files";

const tauri = vi.hoisted(() => ({
  invoke: vi.fn(),
  heard: new Map<string, (e: { payload: unknown }) => void>(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: tauri.invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, cb: (e: { payload: unknown }) => void) => {
    tauri.heard.set(name, cb);
    return () => {};
  },
}));

export { tauri };

/** Node's own `localStorage` is not usable in tests. */
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });

export const { activeId, closeFile, copyAsXlsx, files, notice, onFinish, saveCopy, start } = await import("./files");
export const { editorText, READS, shellPort, useTyping } = await import("./shellPort");
export const { useCellTools } = await import("./cellTools");
export const { chooseLanguage, sheetT, t } = await import("../i18n");

export const file = (over: Partial<OpenFile> = {}): OpenFile =>
  reactive({ id: "f1", name: "Budget.xlsx", folder: "Work", format: "xlsx", readOnly: null, outside: undefined, gone: false, saving: false, unsaved: false, unread: false, password: false, ...over });
/** A port whose pane has nothing to add. */
export const PORT = { ready: () => true, sheetName: () => undefined, cleaning: () => false, onMenu: () => {} };
export const error = (code: string, kind = "failed") => ({ kind, code, message: code, currentVersion: null });

/** The Rust side: cells in memory, one version per write. `write` may be slow or fail. `more` answers first, when it does. */
export function rust(more: (command: string, args: object) => Promise<unknown> | undefined = () => undefined) {
  const cells = new Map<string, string>();
  const state = { version: 1, writes: [] as string[], write: async () => {}, rule: null as object | null, check: async () => {} };
  tauri.invoke.mockImplementation(async (command: string, args: { sheet: string; cells: CellInput[]; base: string }) => {
    const own = more(command, args);
    if (own) return own;
    if (command === "plugin:amba-office|layout")
      return { lastRow: 9, lastCol: 9, defaultRowHeight: 15, defaultColWidth: 9, rowsHiddenByDefault: false, rows: [], cols: [], frozen: null, showGridLines: true, merges: [], sheetIndex: 0, fileVersion: `v${state.version}` };
    if (command === "plugin:amba-office|charts") return { charts: [] };
    if (command === "plugin:amba-office|spills") return [];
    if (command === "plugin:amba-office|notes") return { comments: [], links: [] };
    if (command === "plugin:amba-office|pivots") return { fileVersion: `v${state.version}`, pivots: [] };
    if (command === "plugin:amba-office|filters") return { sheet: null, tables: [] };
    if (command === "plugin:amba-office|replace_find") return { cells: [0, 0], total: 1, truncated: false };
    if (command === "plugin:amba-office|check_numbers") return NUMBERS;
    if (command === "plugin:amba-office|validation_list") return state.rule;
    if (command === "plugin:amba-office|validation_list_accepts") return state.check().then(() => false);
    if (command !== "plugin:amba-office|edit_cells") throw error("read");
    await state.write();
    if (args.base !== `v${state.version}`) throw error("conflict", "conflict");
    state.version++;
    const written = args.cells.map((c) => {
      const key = `${args.sheet}!${c.row},${c.col}`;
      const previous = cells.get(key) ?? "";
      cells.set(key, c.value);
      state.writes.push(`${c.row},${c.col}=${c.value}`);
      return { row: c.row, col: c.col, value: c.value, previous };
    });
    return { fileVersion: `v${state.version}`, revisionId: `r${state.version}`, cells: written, recalculated: 0, wrapped: false };
  });
  return state;
}

/** One formula in B2 was saved with another result than it has. */
export const NUMBERS = { fileVersion: "v1", checked: 3, diffs: [{ sheet: "Jan", row: 1, col: 1, stored: "9", fresh: "5" }], diffTotal: 1, unchecked: 0, uncheckedCells: [], skipped: false };

let w: VueWrapper | null = null;
export const wait = (ms = 30) => new Promise((resolve) => setTimeout(resolve, ms));

export const A1 = { firstRow: 0, firstCol: 0, lastRow: 0, lastCol: 0 };
/** A paste event with a text; jsdom has none. */
export const pasted = (text: string) => Object.assign(new Event("paste", { cancelable: true }), { clipboardData: { getData: (kind: string) => (kind === "text/plain" ? text : "") } }) as unknown as ClipboardEvent;

export type Editor = Awaited<ReturnType<typeof open>>;
/** One file in the assembled editor, without its views: a grid element inside the guarded pane. */
export async function open(f = file()) {
  const typing = useTyping(f);
  let shell!: SheetShell<SheetTab>;
  let made!: ReturnType<typeof useCellTools>;
  const tab = (name: string): SheetTab => ({ name, state: "visible", tabColor: null, chart: false });
  // There is no text field here. This copies `onKeyDown` of its `useSheetEditorView`, on the same
  // keys: one that goes on leaves the check of the text before it (`SheetEditorField.spec.ts`
  // has the real field).
  const nextKey = (e: KeyboardEvent) => {
    if (shell.editor.checking.value && goesOn(e)) shell.editor.leaveCheck();
  };
  const Host = defineComponent({
    setup() {
      const cleaning = ref(false);
      const host = shellPort({ ...PORT, file: f, sheetName: (i) => ["Jan", "Feb"][i], cleaning: () => cleaning.value });
      shell = useSheetShell<SheetTab>({ host: { ...host, edit: typing.watchWrites(host.edit) }, sheets: () => [tab("Jan"), tab("Feb")], emptySheet: tab, showFormulas: () => undefined });
      made = useCellTools(shell, useSheetFrozenView(() => shell.currentSheet.value?.name));
      watch(made.tidy.running, (on) => (cleaning.value = on), { flush: "sync" });
      typing.guard(shell, made);
      shell.attach(made.tools);
      return () => h("section", { onKeydownCapture: (e: KeyboardEvent) => (nextKey(e), typing.onPaste(e)), onPasteCapture: typing.onPaste }, [h("div", { ref: shell.scroller, tabindex: 0, onKeydown: (e: KeyboardEvent) => shell.onKeyDown(e), onPaste: (e: ClipboardEvent) => shell.paste.onPaste(e) })]);
    },
  });
  w = mount(Host, { attachTo: document.body });
  await wait();
  const grid = w.find("div").element;
  const press = (...keys: string[]) => {
    for (const key of keys) grid.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
  };
  /** Types into the active cell and commits, as the editor's own input does. */
  const type = (text: string) => {
    nextKey(new KeyboardEvent("keydown", { key: text[0] }));
    shell.editor.open(text);
    return shell.editor.commit("down");
  };
  return { ...made, typing, shell, grid, press, type };
}

/** Takes the editor away, as closing its file does. */
export function close() {
  w?.unmount();
  w = null;
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  tauri.invoke.mockReset();
  chooseLanguage("en");
});
afterEach(() => {
  close();
  files.splice(0);
  notice.value = null;
});

export const dialog = () => document.querySelector("[data-testid='confirm-dialog']");
export const answer = async (which: string) => {
  document.querySelector<HTMLElement>(`[data-testid='confirm-dialog-${which}']`)!.click();
  await wait();
};
