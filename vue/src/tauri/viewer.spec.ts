// @vitest-environment jsdom
// `viewer` of `OfficeEditor`: with every tool of the sheet nothing is written, and the app gets the handle.
import { enableAutoUnmount, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { OfficeView } from "../document/viewer";
import { pressEverything, runEverything, typeEverything, useClipboard } from "../document/viewer.testkit";
import { fakeContext } from "../word/word.testkit";
import { rust, tauri, wait } from "./shellPort.testkit";

const lock = vi.hoisted(() => ({ off: false }));
vi.mock("../document/viewer", async (orig) => {
  const real = await orig<typeof import("../document/viewer")>();
  return { ...real, readsOnly: (calls: object, reads: Record<string, true>) => (lock.off ? calls : real.readsOnly(calls, reads)) };
});

const { default: OfficeEditor } = await import("./OfficeEditor.vue");
const { default: SheetPane } = await import("./SheetPane.vue");

const FILE = { id: "f1", name: "Budget.xlsx", folder: "Work", format: "xlsx", readOnly: null };
const NOTE = { place: "Jan!A1", row: 0, col: 0, author: "Ann", text: "why?", at: null, byAgent: false, done: false, replies: [] };
/** What a viewer may ask the plugin. */
const READS = ["locale", "has_password", "font_faces", "tabs", "layout", "tile", "notes", "charts", "spills", "pivots", "tidy_info", "print_layout"];
const written = () => [...new Set(tauri.invoke.mock.calls.map(([c]) => String(c).replace("plugin:amba-office-tauri|", "")))].filter((c) => !READS.includes(c));

interface Shell {
  sel: { select(row: number, col: number): void };
  editor: { open(text: string): void };
  focusGrid(): void;
}
async function open(props: Record<string, unknown> = {}) {
  const state = rust((command) => {
    const name = command.replace("plugin:amba-office-tauri|", "");
    if (name === "tabs") return Promise.resolve({ sheets: ["Jan", "Feb"].map((sheet) => ({ name: sheet, state: "visible", tabColor: null, chart: false })), activeTab: 0 });
    if (name === "notes") return Promise.resolve({ comments: [NOTE], links: [] });
    if (["close", "has_password"].includes(name)) return Promise.resolve();
    return undefined;
  });
  const w = mount(OfficeEditor, { props: { language: "en", file: FILE, ...props }, attachTo: document.body });
  await vi.waitFor(() => expect(w.findComponent(SheetPane).exists()).toBe(true));
  await wait(60);
  const setup = () => (w.findComponent(SheetPane).vm.$ as unknown as { setupState: { shell: Shell; menu: { items?: { id: string; run(): void }[] } | null } }).setupState;
  const has = (part: string) => w.find(part).exists();
  return { w, state, setup, has, exposed: w.vm as unknown as { view: OfficeView | null }, parts: () => ["[data-tool-tab]", ".canvas-topbar", "[data-testid='sheet-tab']"].map(has) };
}

let restore = () => {};
beforeEach(() => {
  lock.off = false;
  const { ctx } = fakeContext();
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => ctx as never);
});
afterEach(async () => {
  restore();
  await wait();
  vi.restoreAllMocks();
});
enableAutoUnmount(afterEach);

describe.each([["with the lock", false], ["by its parts alone", true]])("a workbook with every tool, %s", (_, off) => {
  it("is not written, whatever is pressed or picked", async () => {
    lock.off = off;
    vi.spyOn(console, "error").mockImplementation(() => {});
    ({ restore } = useClipboard(async () => {}));
    const e = await open({ viewer: true });
    const root = e.w.find("[data-testid='canvas-sheet-viewer']").element;
    const ids = new Set<string>();
    for (const at of [[0, 0], [2, 2]] as const) {
      e.setup().shell.sel.select(at[0], at[1]);
      e.setup().shell.focusGrid();
      await typeEverything(root, wait);
      await pressEverything(root, wait);
      e.w.find("[data-testid='canvas-scroller']").element.dispatchEvent(new KeyboardEvent("keydown", { key: "F10", shiftKey: true, bubbles: true }));
      await wait();
      (await runEverything([e.setup().menu ?? {}], wait)).forEach((id) => ids.add(id));
    }
    // Panes are frozen for this view only, and the PDF is a file of its own.
    expect([...ids]).toEqual(["copy", "copy-values", "freeze-at", "freeze-row", "freeze-col", "export-pdf", "unfreeze"]);
    expect(written()).toEqual([]);
    expect(e.state.writes).toEqual([]);
  });
});

describe("the component", () => {
  it("shows no bar, and gives the app the handle by the ref and by its event", async () => {
    const e = await open({ viewer: true });
    expect(e.parts()).toEqual([false, false, false]);
    const views = () => (e.w.emitted("view") ?? []) as [OfficeView | null][];
    expect(views().at(-1)![0]).toBe(e.exposed.view);
    expect(e.exposed.view).toMatchObject({ kind: "sheet" });
    const told = views().length;
    e.exposed.view!.parts.go(1);
    await wait();
    expect([e.exposed.view!.parts.current, views().length > told]).toEqual([1, true]);
    await e.w.setProps({ viewer: { navigator: true } });
    expect(e.parts()).toEqual([false, false, true]);
  });

  it("becomes a viewer once what is typed is saved, and an editor again", async () => {
    const e = await open();
    expect(e.parts()).toEqual([true, true, true]);
    e.setup().shell.editor.open("7");
    await e.w.setProps({ viewer: true });
    await vi.waitFor(() => expect(e.parts()).toEqual([false, false, false]));
    expect(e.state.writes).toEqual(["0,0=7"]);
    expect(e.w.emitted("state")!.at(-1)![0]).toBe("read-only");
    await e.w.setProps({ viewer: false });
    await vi.waitFor(() => expect(e.parts()).toEqual([true, true, true]));
    await wait(60);
    expect(e.w.emitted("state")!.at(-1)![0]).toBe("saved");
    expect(tauri.invoke.mock.calls.filter(([c]) => c === "plugin:amba-office-tauri|close")).toEqual([]);
  });

  it("keeps its View bar with `read-only`", async () => {
    const e = await open({ readOnly: true });
    expect(e.parts()).toEqual([true, true, true]);
  });
});
