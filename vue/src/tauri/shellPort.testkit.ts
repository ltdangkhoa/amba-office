/** One file in the assembled editor over a Rust side that is not there, for the specs of this folder. */
import { mount, type VueWrapper } from "@vue/test-utils";
import { goesOn, NUMBERS_EN_US, type SheetTab } from "amba-office-render";
import { useSheetFrozenView, useSheetShell, type SheetShell, type SheetTextKey, type SheetTextParams } from "../sheet";
import { afterEach, beforeEach, expect, vi } from "vitest";
import { computed, defineComponent, effectScope, h, nextTick, reactive, ref, toRaw, watch } from "vue";
import type { CellInput } from "./commands";
import type { Office, OfficeToolbar } from "./office";
import type { CellPlace, Finish, OfficeFile, OfficeNotice, OpenFile } from "./openFile";

const tauri = vi.hoisted(() => ({
  invoke: vi.fn(),
  heard: new Map<string, (e: { payload: unknown }) => void>(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: tauri.invoke }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: () => ({ label: "main" }) }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, cb: (e: { payload: unknown }) => void) => {
    tauri.heard.set(name, cb);
    return () => {};
  },
}));

export { tauri };

/** Node's own `localStorage` is not usable in tests. */
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });

const { createOffice } = await import("./office");
const { useWords } = await import("./words");
export const { canCloseAll, listenToFiles: start } = await import("./shownFiles");
const ports = await import("./shellPort");
export const { READS } = ports;
export const { useCellTools } = await import("./cellTools");
const { sheetWords } = await import("./sheetWords");

// ─── An app around the editors: its files, the one in front, its line for notices, its language ───
export const files = reactive<OpenFile[]>([]);
export const activeId = ref<string | null>(null);
export const notice = ref<OfficeNotice | null>(null);
export const author = ref("");
export const toolbar = ref<OfficeToolbar>({});
const language = ref("en");
export const words = effectScope(true).run(() => useWords(() => language.value, () => undefined))!;
export const { t, errorText } = words;
export const sheetT = sheetWords(words);
export async function chooseLanguage(code: string) {
  language.value = code;
  await vi.waitFor(() => expect(words.language.value).toBe(code));
}

const offices = new WeakMap<OpenFile, Office>();
const made: Office[] = [];
/** The editor's side of a file that `file` made. */
export const officeOf = (f: OpenFile): Office => offices.get(toRaw(f))!;

/** An open file with the editor's side of it. */
export function file({ viewer, ...over }: Partial<OpenFile> & { viewer?: boolean } = {}): OpenFile {
  const info: OfficeFile = { id: "f1", name: "Budget.xlsx", folder: "Work", format: "xlsx", readOnly: null };
  const office = createOffice({
    file: { ...info, ...over },
    startAt: over.startAt,
    words,
    locale: computed(() => ({ language: language.value, numbers: NUMBERS_EN_US })),
    dark: ref(false),
    author: () => author.value,
    app: () => ({
      notice: (n) => (notice.value = n),
      openCopy(copy, startAt) {
        files.push(file({ ...copy, startAt }));
        activeId.value = copy.id;
      },
    }),
    toolbar: () => toolbar.value,
    settings: "test",
    notice: () => {},
    failed: () => {},
    viewer: () => viewer,
    attention: () => (activeId.value = office.file.id),
  });
  if (viewer) office.file.viewOnly = true;
  offices.set(toRaw(office.file), office);
  made.push(office);
  return office.file;
}

const idOf = (id: string) => officeOf(files.find((f) => f.id === id)!);
export const saveCopy = (id: string) => idOf(id).saveCopy();
export const copyAsXlsx = (id: string, at?: CellPlace) => idOf(id).copyAsXlsx(at);
export const onFinish = (id: string, finish: Finish) => idOf(id).onFinish(finish);
/** Closes a tab of the app: the editor is asked, and goes with its file. */
export async function closeFile(id: string) {
  const office = idOf(id);
  if (!(await office.canClose())) return;
  files.splice(files.findIndex((f) => f.id === id), 1);
  notice.value = null;
  await nextTick();
  await office.leave();
}

export const editorText = (f: Pick<OpenFile, "format" | "readOnly">, key: SheetTextKey, params?: SheetTextParams) => ports.editorText({ ...words, file: f }, key, params);
type PortOptions = Omit<Parameters<typeof ports.shellPort>[0], "office">;
export const shellPort = ({ file: f, ...o }: PortOptions & { file: OpenFile }) => ports.shellPort({ office: officeOf(f), ...o });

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
    if (command === "plugin:amba-office-tauri|layout")
      return { lastRow: 9, lastCol: 9, defaultRowHeight: 15, defaultColWidth: 9, rowsHiddenByDefault: false, rows: [], cols: [], frozen: null, showGridLines: true, merges: [], sheetIndex: 0, fileVersion: `v${state.version}` };
    if (command === "plugin:amba-office-tauri|charts") return { charts: [] };
    if (command === "plugin:amba-office-tauri|spills") return [];
    if (command === "plugin:amba-office-tauri|names") return [];
    if (command === "plugin:amba-office-tauri|notes") return { comments: [], links: [] };
    if (command === "plugin:amba-office-tauri|pivots") return { fileVersion: `v${state.version}`, pivots: [] };
    if (command === "plugin:amba-office-tauri|filters") return { sheet: null, tables: [] };
    if (command === "plugin:amba-office-tauri|replace_find") return { cells: [0, 0], total: 1, truncated: false };
    if (command === "plugin:amba-office-tauri|check_numbers") return NUMBERS;
    if (command === "plugin:amba-office-tauri|validation_list") return state.rule;
    if (command === "plugin:amba-office-tauri|validation_list_accepts") return state.check().then(() => false);
    if (command !== "plugin:amba-office-tauri|edit_cells") throw error("read");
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
  const typing = ports.useTyping(officeOf(f));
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
      made = useCellTools(officeOf(f), shell, useSheetFrozenView(() => shell.currentSheet.value?.name));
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
  language.value = "en";
  author.value = "";
  toolbar.value = {};
});
afterEach(() => {
  close();
  files.splice(0);
  notice.value = null;
  made.splice(0).forEach((office) => void office.leave());
});

export const dialog = () => document.querySelector("[data-testid='confirm-dialog']");
export const answer = async (which: string) => {
  document.querySelector<HTMLElement>(`[data-testid='confirm-dialog-${which}']`)!.click();
  await wait();
};
