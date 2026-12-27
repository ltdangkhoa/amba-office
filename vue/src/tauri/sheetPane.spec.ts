// @vitest-environment jsdom
// The real sheet editor in its pane, over a Rust side that is not there.
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h } from "vue";
import { fakeContext } from "../../../vue/src/word/word.testkit";
import { activeId, closeFile, error, file, files, notice, rust, start, t, tauri, wait } from "../src/host/shellPort.testkit";

const { default: SheetPane } = await import("../src/SheetPane.vue");
const { paneOf } = await import("../src/host/panes");

const NAME = "Budget.xlsx";
const NOTE = { place: "Jan!A1", row: 0, col: 0, author: "Ann", text: "why?", at: null, byAgent: false, done: false, replies: [] };
const closeWindow = async () => {
  tauri.heard.get("studio-closing")!({ payload: null });
  const answers = () => tauri.invoke.mock.calls.filter(([c]) => c === "studio_close_ready");
  await vi.waitFor(() => expect(answers()).toHaveLength(1), 3000);
  const [[, answer]] = answers();
  tauri.invoke.mockClear();
  return (answer as { ready: boolean }).ready;
};

let w: VueWrapper | null = null;
const by = (id: string) => w!.find(`[data-testid='${id}']`);
async function open() {
  const sent: { at: object; edit: object }[] = [];
  let [write, notes] = [async () => {}, [NOTE]];
  const state = rust((cmd, args) => {
    if (cmd === "studio_startup") return Promise.resolve({ opened: { files: [], failed: [] }, language: "en" });
    if (cmd === "plugin:amba-office|tabs") return Promise.resolve({ sheets: ["Jan", "Feb"].map((name) => ({ name, state: "visible", tabColor: null, chart: false })), activeTab: 0 });
    if (cmd === "plugin:amba-office|notes") return Promise.resolve({ comments: (args as { sheet: string }).sheet === "Jan" ? notes : [], links: [] });
    if (cmd === "plugin:amba-office|edit_note")
      return write().then(() => {
        sent.push(args as (typeof sent)[number]);
        return { fileVersion: `v${++state.version}`, revisionId: `r${sent.length}`, recalculated: 0 };
      });
    if (/^(plugin:amba-office\|close|studio_close_ready)$/.test(cmd)) return Promise.resolve();
    return undefined;
  });
  await start();
  files.push(file({ name: NAME }));
  activeId.value = "f1";
  w = mount(defineComponent({ setup: () => () => files.map((f) => h(paneOf(f), { key: f.id, file: f, shown: f.id === activeId.value })) }), { attachTo: document.body });
  await flushPromises();
  await wait(60);
  // What the cell menu and the keys act on.
  const { shell, cells } = (w.findComponent(SheetPane).vm.$ as unknown as { setupState: { shell: { sel: { select(row: number, col: number): void } }; cells: { openComment(): void; openLinkBox(): void } } }).setupState;
  return { sent, state, cells, select: (row: number, col: number) => shell.sel.select(row, col), gone: () => void (state.version++, (notes = [])), failWith: (e: object | null) => void (write = async () => { if (e) throw e; }) };
}
/** Opens the box of a cell, and types. */
async function typeAt(e: Awaited<ReturnType<typeof open>>, [row, col]: [number, number], field: string, text: string) {
  e.select(row, col);
  if (field === "canvas-link-address") e.cells.openLinkBox();
  else e.cells.openComment();
  await wait();
  await by(field).setValue(text);
}
const waits = (value: string, place: string) => t("box_waits", { name: NAME, value, place });

beforeEach(() => {
  const { ctx } = fakeContext();
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => ctx as never);
});
afterEach(() => {
  w?.unmount();
  w = null;
  vi.restoreAllMocks();
});

describe("closing a workbook over a box with typed text", () => {
  it.each([
    ["the text of a new note", "canvas-note-text", [4, 1], "B5"],
    ["a changed note", "canvas-note-text", [0, 0], "A1"],
    ["a reply", "canvas-note-reply", [0, 0], "A1"],
    ["the address of a link", "canvas-link-address", [4, 1], "B5"],
  ] as const)("keeps the file open for %s, says where it is, and closes once it is dropped", async (_, field, at, cell) => {
    const e = await open();
    await typeAt(e, [...at], field, "https://example.com/x");
    await closeFile("f1");
    expect([files.length, notice.value]).toEqual([1, { text: waits("https://example.com/x", `Jan!${cell}`), warn: true }]);
    expect((by(field).element as HTMLInputElement).value).toBe("https://example.com/x");
    expect(await closeWindow()).toBe(false);
    expect(e.sent).toEqual([]);
    await by("canvas-note-dialog").trigger("keydown", { key: "Escape" });
    expect(await closeWindow()).toBe(true);
    await closeFile("f1");
    expect(files).toEqual([]);
  });

  it("does so for a text in the box of another cell, and closes once it is saved", async () => {
    const e = await open();
    await typeAt(e, [4, 1], "canvas-note-text", "Later");
    e.select(0, 0);
    e.cells.openComment();
    await wait();
    await closeFile("f1");
    expect([files.length, notice.value?.text]).toEqual([1, waits("Later", "Jan!B5")]);
    e.select(4, 1);
    e.cells.openComment();
    await wait();
    await by("canvas-note-save").trigger("click");
    await wait();
    expect(e.sent).toMatchObject([{ at: { row: 4, col: 1 }, edit: { kind: "setComment", text: "Later" } }]);
    await closeFile("f1");
    expect(files).toEqual([]);
  });

  it("waits for a note on its way, and stays open when the file refuses it", async () => {
    const e = await open();
    await typeAt(e, [4, 1], "canvas-note-text", "Slow");
    e.failWith(error("write"));
    await by("canvas-note-save").trigger("click");
    await closeFile("f1");
    expect(files).toHaveLength(1);
    expect((by("canvas-note-text").element as HTMLTextAreaElement).value).toBe("Slow");
    e.failWith(null);
    await by("canvas-note-save").trigger("click");
    await closeFile("f1");
    expect([files.length, e.sent.length]).toEqual([0, 1]);
  });

  it("does not wait for a box that was only opened, or holds nothing but spaces", async () => {
    const e = await open();
    await typeAt(e, [4, 1], "canvas-note-text", "  ");
    await closeFile("f1");
    expect(files).toEqual([]);
  });

  it("shows a text whose note another program took away", async () => {
    const e = await open();
    await typeAt(e, [0, 0], "canvas-note-reply", "Precious");
    e.select(4, 1);
    e.cells.openComment();
    await wait();
    e.gone();
    files[0].outside = "v9";
    await wait(120);
    expect(notice.value).toEqual({ text: t("text_dropped", { value: "Precious", place: "Jan!A1" }), warn: true });
    await closeFile("f1");
    expect(files).toEqual([]);
  });
});
