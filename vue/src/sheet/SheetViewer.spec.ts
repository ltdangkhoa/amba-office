// The sheet of a host with bars of its own: nothing of the editor but the grid, no write whatever is pressed, and the
// handle for zoom, sheets and find. Once with the lock on the port, and once by the parts alone. The tools that a host
// adds are in `tauri/viewer.spec.ts`.
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { LIGHT_PALETTE } from "amba-office-render";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick, shallowRef } from "vue";
import type { OfficeViewer } from "../document/viewer";
import { pressEverything, runEverything, said, typeEverything, useClipboard } from "../document/viewer.testkit";

const lock = vi.hoisted(() => ({ off: false }));
vi.mock("../document/viewer", async (orig) => {
  const real = await orig<typeof import("../document/viewer")>();
  return { ...real, readsOnly: (calls: object, reads: Record<string, true>) => (lock.off ? calls : real.readsOnly(calls, reads)) };
});

import SheetEditor from "./SheetEditor.vue";
import { SHEET_READS, type SheetEditTransport, type SheetShellPort } from "./sheetEditPorts";
import { memoryShell, recordingContext } from "./sheetPort.testkit";
import { useSheetShell, type SheetShell } from "./useSheetShell";

let w: VueWrapper | null = null;
let restore = () => {};
const writes: string[] = [];
const by = (name: string) => w!.find(`[data-testid="${name}"]`);

beforeEach(() => {
  lock.off = false;
  writes.length = 0;
  let frame = 0;
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => (queueMicrotask(() => cb(0)), ++frame));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(800);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
});
afterEach(() => {
  restore();
  w?.unmount();
  w = null;
  document.documentElement.removeAttribute("style");
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function settle() {
  for (let i = 0; i < 8; i++) {
    await flushPromises();
    await nextTick();
  }
}

async function open(over: Partial<SheetShellPort> = {}) {
  const sheets = [
    { name: "Jan", cells: [{ row: 0, col: 0, value: "Item" }, { row: 1, col: 0, value: "Pear" }, { row: 1, col: 1, value: 12 }, { row: 4, col: 2, value: "pear tree" }] },
    { name: "Feb", cells: [{ row: 0, col: 0, value: "Plum" }, { row: 2, col: 1, value: "Pears" }] },
  ];
  const memory = memoryShell(sheets, over);
  const { edit } = memory.host;
  /** Every call that is no read counts as a write. */
  const watched = Object.fromEntries(Object.entries(edit).map(([name, call]) => [name, name in SHEET_READS ? call : (...a: never[]) => (writes.push(name), (call as (...a: never[]) => unknown)(...a))])) as unknown as SheetEditTransport;
  const canvas = recordingContext();
  let shell!: SheetShell;
  w = mount(defineComponent({
    setup() {
      shell = useSheetShell({
        host: { ...memory.host, edit: watched }, sheets: () => sheets.map((s) => ({ name: s.name })), emptySheet: (name) => ({ name }), showFormulas: () => undefined,
        context: () => Object.assign(canvas.ctx, { canvas: { width: 800, height: 600 } }) as never,
      });
      shell.attach();
      return () => h(SheetEditor, { shell, hasChips: true }, { bar: () => h("p", { "data-testid": "own-bar" }), "footer-end": () => h("p", { "data-testid": "own-end" }) });
    },
  }), { attachTo: document.body });
  await settle();
  const active = () => `${w!.find(".sel-active").attributes("data-row")},${w!.find(".sel-active").attributes("data-col")}`;
  const key = async (name: string, held: object = {}) => {
    const down = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...held });
    by("canvas-scroller").element.dispatchEvent(down);
    await settle();
    return down.defaultPrevented;
  };
  return { ...memory, shell, active, key, canvas, root: by("canvas-sheet-viewer").element };
}

describe.each([["with the lock", false], ["by its parts alone", true]])("a workbook only shown, %s", (_, off) => {
  it("is not written, whatever is pressed, typed or picked", async () => {
    lock.off = off;
    ({ restore } = useClipboard(async () => {}));
    const e = await open({ viewer: { navigator: true } });
    for (const [row, col] of [[1, 1], [3, 3]]) {
      e.shell.sel.select(row, col);
      e.shell.focusGrid();
      await typeEverything(e.root, settle);
      await pressEverything(e.root, settle);
      e.shell.sel.selectRect({ firstRow: 0, lastRow: 3, firstCol: 0, lastCol: 1 });
      await typeEverything(e.root, settle);
      const at = { bubbles: true, cancelable: true, clientX: 120, clientY: 60 };
      for (const [type, button] of [["pointerdown", 0], ["mousedown", 0], ["dblclick", 0], ["contextmenu", 2]] as const) by("canvas-scroller").element.dispatchEvent(new MouseEvent(type, { ...at, button }));
      window.dispatchEvent(new MouseEvent("pointerup", at));
      await settle();
      expect(by("canvas-cell-editor").exists()).toBe(false);
    }
    for (const tab of w!.findAll("[data-testid='sheet-tab']")) for (const type of ["click", "dblclick", "contextmenu"]) await tab.trigger(type);
    for (const button of e.root.querySelectorAll("button")) button.click();
    await settle();
    expect(e.seen.menus.length).toBeGreaterThan(1);
    expect(await runEverything(e.seen.menus, settle)).toEqual(["copy", "copy-values"]);
    expect(writes).toEqual([]);
  });
});

it("the same keys write in an editor", async () => {
  const e = await open();
  e.shell.focusGrid();
  await typeEverything(e.root, settle);
  await pressEverything(e.root, settle);
  expect(writes.length).toBeGreaterThan(0);
});

describe("what a viewer shows", () => {
  const parts = () => [".canvas-topbar", "[data-testid='own-bar']", "[data-testid='sheet-tab']", "[data-testid='own-end']", ".sel-active.read-only"].map((part) => w!.find(part).exists());
  it("is the grid, with the tabs only when the host asks for them", async () => {
    await open({ locked: () => true });
    expect(parts()).toEqual([true, true, true, true, true]);
    w!.unmount();
    const viewer = shallowRef<OfficeViewer>(true);
    const e = await open({ viewer });
    expect(parts()).toEqual([false, false, false, false, false]);
    expect([...e.root.children].map((c) => c.className)).toEqual(["canvas-body"]);
    viewer.value = { navigator: true };
    await nextTick();
    expect(parts()).toEqual([false, false, true, false, false]);
  });

  it("has no banner for an old format", async () => {
    const file = { key: () => "book", has: () => true, editableFormat: () => true, sheetsEditable: () => true, sheetless: () => false, binaryExt: () => ".xls" as const, name: () => "book.xls" };
    const e = await open({ viewer: true, file, readOnlyFormat: () => true });
    expect([...e.root.children].map((c) => c.className)).toEqual(["canvas-body"]);
  });

  it("leaves \u2318F to the host and says nothing about edits; the keys select, zoom and copy", async () => {
    const copied: string[] = [];
    ({ restore } = useClipboard(async (text) => void copied.push(text)));
    const e = await open({ viewer: true });
    expect([await e.key("f", { metaKey: true }), await e.key("f", { ctrlKey: true })]).toEqual([false, false]);
    await e.key("7");
    await e.key("F2");
    expect([w!.find("input, textarea").exists(), by("canvas-notice").exists()]).toEqual([false, false]);
    await e.key("ArrowDown");
    await e.key("ArrowRight", { shiftKey: true });
    expect(e.active()).toBe("1,1");
    await e.key("c", { metaKey: true });
    expect(copied).toEqual(["Pear\t12"]);
    expect(by("canvas-notice").text()).toBe("canvas_copied 2");
  });
});

describe("a viewer and the keyboard", () => {
  it("takes the focus by Tab, has the name of the cell, and lets Tab go on", async () => {
    const e = await open({ viewer: true });
    const grid = by("canvas-scroller");
    const spoken = () => by("canvas-cell-spoken").text();
    expect([grid.attributes("tabindex"), grid.attributes("aria-label"), spoken()]).toEqual(["0", "A1", "A1 Item"]);
    e.shell.focusGrid();
    expect(document.activeElement).toBe(grid.element);
    await e.key("ArrowDown");
    await e.key("ArrowRight");
    expect([grid.attributes("aria-label"), spoken()]).toEqual(["B2", "B2 12"]);
    for (const shiftKey of [false, true]) expect([await e.key("Tab", { shiftKey }), e.active()]).toEqual([false, "1,1"]);
    expect(w!.find("input, textarea, [contenteditable]").exists()).toBe(false);
  });

  it("is not there in an editor, whose field has the focus and the name", async () => {
    const e = await open();
    const grid = by("canvas-scroller");
    expect([grid.attributes("tabindex"), grid.attributes("role"), grid.attributes("aria-label"), by("canvas-cell-spoken").exists()]).toEqual(["-1", undefined, undefined, false]);
    expect(w!.find("textarea[aria-label='A1']").exists()).toBe(true);
    expect(await e.key("Tab")).toBe(true);
  });
});

describe("the handle", () => {
  it("tells and sets the zoom and the sheet", async () => {
    const e = await open({ viewer: true });
    const { view } = e.shell;
    const heard = vi.fn();
    view.onChange(heard);
    expect(said(view)).toEqual({ kind: "sheet", percent: 100, fitted: false, count: 2, current: 0, names: ["Jan", "Feb"], query: "", found: 0, more: false, at: -1, options: null });
    expect(view.zoom.fit).toBeNull();
    view.zoom.set(150);
    await settle();
    expect(view.zoom.percent).toBe(150);
    view.zoom.step(1);
    await settle();
    expect(view.zoom.percent).toBeGreaterThan(150);
    expect(heard).toHaveBeenCalled();
    view.parts.go(1);
    await settle();
    expect([view.parts.current, e.savedSheet()]).toEqual([1, 1]);
    view.parts.go(-5);
    expect(view.parts.current).toBe(0);
  });

  it("finds on the sheet shown without a bar, and leaves the focus where it is", async () => {
    const e = await open({ viewer: true });
    const { find, parts } = e.shell.view;
    const box = document.body.appendChild(document.createElement("input"));
    box.focus();
    find.search("pear");
    await settle();
    expect([find.query, find.count, find.current, e.active()]).toEqual(["pear", 2, 0, "1,0"]);
    find.next();
    await settle();
    expect([find.current, e.active()]).toEqual([1, "4,2"]);
    find.previous();
    await settle();
    expect([find.current, e.active(), w!.find("input").exists()]).toEqual([0, "1,0", false]);
    parts.go(1);
    await settle();
    expect([find.query, find.count, find.current]).toEqual(["pear", 1, -1]);
    find.clear();
    await settle();
    expect([find.query, find.count, find.current, document.activeElement === box]).toEqual(["", 0, -1, true]);
    box.remove();
  });
});

describe("the colours of the grid", () => {
  const painted = (e: Awaited<ReturnType<typeof open>>, colour: string) => e.canvas.calls.some((c) => c.fillStyle === colour);
  it("are its own, or those the host sets for it, also later", async () => {
    const e = await open();
    expect(painted(e, LIGHT_PALETTE.headerText)).toBe(true);
    e.canvas.calls.length = 0;
    document.documentElement.style.setProperty("--ao-sheet-header-text", "rgb(1, 2, 3)");
    await settle();
    await vi.waitFor(() => expect(painted(e, "rgb(1, 2, 3)")).toBe(true));
    expect(painted(e, LIGHT_PALETTE.headerText)).toBe(false);
  });
});
