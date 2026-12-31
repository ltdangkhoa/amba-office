// @vitest-environment jsdom
// A .csv file in its pane, over a Rust side that is not there.
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { h } from "vue";
import { fakeContext } from "../word/word.testkit";
import { error, file, files, notice, officeOf, rust, t, tauri, wait } from "./shellPort.testkit";

const { default: SheetPane } = await import("./SheetPane.vue");

let w: VueWrapper | null = null;
/** What saving as .ods gives: null when the dialog is cancelled. */
let odsCopy: object | null = null;
const by = (id: string) => w!.find(`[data-testid='${id}']`);
const menu = () => (w!.findComponent(SheetPane).vm.$ as unknown as { setupState: any }).setupState;
const sent = (command: string) => tauri.invoke.mock.calls.filter(([c]) => c === `plugin:amba-office-tauri|${command}`).map(([, args]) => args);

/** The versions carry how the file is read, as the plugin's do. */
async function open(over: Parameters<typeof file>[0] = {}) {
  const how = { encoding: "windows-1258", bom: false, delimiter: ";", encodingChosen: false, delimiterChosen: false, cutsColumns: false };
  const version = () => `v${state.version}${how.delimiterChosen ? how.delimiter : ""}`;
  const state = rust((cmd, args) => {
    const a = args as Record<string, any>;
    const name = cmd.replace(/.*\|/, "");
    if (name === "tabs") return Promise.resolve({ sheets: [{ name: "Sheet 1", state: "visible", tabColor: null, chart: false }], activeTab: 0 });
    if (name === "layout")
      return Promise.resolve({ lastRow: 9, lastCol: 9, defaultRowHeight: 15, defaultColWidth: 9, rowsHiddenByDefault: false, rows: [], cols: [], frozen: null, showGridLines: true, merges: [], sheetIndex: 0, fileVersion: version() });
    if (name === "text_format") return Promise.resolve({ ...how });
    if (name === "read_text_as") {
      Object.assign(how, { encoding: a.encoding ?? "windows-1258", delimiter: a.delimiter ?? ";", encodingChosen: !!a.encoding, delimiterChosen: !!a.delimiter });
      return Promise.resolve({ ...how });
    }
    if (name === "convert_text" || name === "undo") {
      if (a.base !== version()) return Promise.reject(error("conflict", "conflict"));
      state.version++;
      Object.assign(how, name === "undo" ? { encoding: "windows-1258", bom: false } : { encoding: a.encoding, bom: true });
      return Promise.resolve({ fileVersion: version(), revisionId: `r${state.version}`, recalculated: 0, ...how });
    }
    if (name === "copy_as_ods") return Promise.resolve(odsCopy);
    return undefined;
  });
  files.push(file({ name: "a.csv", format: "csv", ...over }));
  w = mount({ setup: () => () => files.map((f) => h(SheetPane, { key: f.id, office: officeOf(f), shown: true })) }, { attachTo: document.body });
  await settled();
  return state;
}
async function settled() {
  await flushPromises();
  await wait(60);
}
/** Runs an entry of the button's menu. */
async function pick(...ids: string[]) {
  let items = menu().textFormat.menu();
  for (const id of ids.slice(0, -1)) items = items.find((i: any) => i.id === id).children;
  items.find((i: any) => i.id === ids.at(-1)).run();
  await settled();
}

beforeEach(() => {
  const { ctx } = fakeContext();
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => ctx as never);
});
afterEach(() => {
  w?.unmount();
  w = null;
  files.splice(0);
  vi.restoreAllMocks();
});

describe("a delimited file in the editor", () => {
  it("has the tools of what it can hold, and no others", async () => {
    await open();
    const tools = w!.findAll("[data-tool-tab]").map((p) => `${p.attributes("data-tool-tab")}: ${p.findAll(".fb-items button, .fb-items select").map((c) => c.attributes("data-testid")!.replace("fb-", "")).join(" ")}`);
    expect(tools.filter((x) => !x.endsWith(": "))).toEqual(["home: undo redo clearContents", "insert: insertCells deleteCells", "view: canvas-zoom"]);
    expect(by("canvas-legacy-banner").exists()).toBe(false);
  });

  it("asks for it in the person's language, and says how it is read", async () => {
    await open();
    expect(sent("tabs")[0]).toEqual({ id: "f1", language: "en" });
    expect(by("text-format").text()).toBe("CSV · ; · Windows-1258");
    await by("text-format").trigger("click");
    expect(by("canvas-text-encoding").exists() || document.body.textContent!.includes(t("text_encoding"))).toBe(true);
  });

  it("reads it another way: the grid asks again, a found choice stays free, and the steps to undo go", async () => {
    await open();
    const { editor } = menu().shell;
    editor.record({ sheet: "Sheet 1", cells: [], wide: true, replay: async () => true });
    expect(editor.undoStack.value).toHaveLength(1);
    const before = sent("layout").length;
    await pick("text-delimiter", "text-split-comma");
    expect(sent("read_text_as")).toEqual([{ id: "f1", encoding: null, delimiter: "," }]);
    expect(sent("layout").length).toBeGreaterThan(before);
    expect(by("text-format").text()).toBe("CSV · , · Windows-1258");
    expect(menu().shell.grid.layout.value.fileVersion).toBe("v1,");
    expect(editor.undoStack.value).toHaveLength(0);
    await pick("text-encoding", "text-read-shift_jis");
    expect(sent("read_text_as")[1]).toEqual({ id: "f1", encoding: "shift_jis", delimiter: "," });
    await pick("text-delimiter", "text-auto");
    expect(sent("read_text_as")[2]).toEqual({ id: "f1", encoding: "shift_jis", delimiter: null });
  });

  it("does not while a cell is open: its text would go into another cell", async () => {
    await open();
    menu().shell.sel.select(1, 1);
    menu().shell.editor.open();
    await settled();
    await pick("text-delimiter", "text-split-comma");
    expect(sent("read_text_as")).toEqual([]);
    expect(notice.value).toMatchObject({ text: t("text_busy"), warn: true });
  });

  it("saves it in another encoding as one step to undo", async () => {
    await open();
    await pick("text-save-in", "text-save-utf-8");
    expect(sent("convert_text")).toEqual([{ id: "f1", encoding: "utf-8", base: "v1" }]);
    expect(by("text-format").text()).toBe("CSV · ; · UTF-8");
    expect(notice.value!.text).toBe(t("text_saved_in", { encoding: "UTF-8" }));
    await menu().shell.editor.undo();
    await settled();
    expect(sent("undo")).toEqual([{ id: "f1", revision: "r2", base: "v2" }]);
    expect(by("text-format").text()).toBe("CSV · ; · Windows-1258");
  });

  it("shows the button in a viewer too, without tabs and without a way to save", async () => {
    await open({ viewer: true });
    expect(by("text-format").text()).toBe("CSV · ; · Windows-1258");
    expect(w!.find(".canvas-footer").element.children).toHaveLength(1);
    expect(menu().textFormat.menu().map((i: any) => i.id)).toEqual(["text-encoding", "text-delimiter"]);
    await pick("text-encoding", "text-read-utf-8");
    expect(by("text-format").text()).toBe("CSV · ; · UTF-8");
  });

  it("offers no way to save it where it is read-only", async () => {
    await open({ readOnly: "disk" });
    expect(menu().textFormat.menu().map((i: any) => i.id)).toEqual(["text-encoding", "text-delimiter", "text-copy-xlsx", "text-copy-ods"]);
  });

  it("saves an .ods copy with the numbers of the person's language, and opens it", async () => {
    await open();
    odsCopy = { id: "f2", name: "a.ods", folder: "Work", format: "ods", readOnly: "format" };
    await pick("text-copy-ods");
    expect(tauri.invoke.mock.calls.filter(([c]) => c === "plugin:amba-office-tauri|copy_as_ods").map(([, a]) => a)).toMatchObject([{ id: "f1", locale: { language: expect.any(String) } }]);
    expect(files.map((f) => f.name)).toEqual(["a.csv", "a.ods"]);
    expect(notice.value).toMatchObject({ text: t("copy_saved", { name: "a.ods" }), warn: false });
    // Nothing more once the person cancels the dialog.
    odsCopy = null;
    await pick("text-copy-ods");
    expect(files).toHaveLength(2);
  });
});
