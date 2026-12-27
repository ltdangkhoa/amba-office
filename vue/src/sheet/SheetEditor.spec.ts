// The assembled editor over a workbook in memory, without any tool of a host: it opens, selects,
// writes a typed value, undoes it, changes the sheet and finds. Then the order in which plugged-in
// tools get a key they share, and where the slots are drawn.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { defineComponent, h, nextTick, type Slots } from "vue";
import SheetEditor from "./SheetEditor.vue";
import { memoryShell, recordingContext } from "./sheetPort.testkit";
import type { SheetShellPort } from "./sheetEditPorts";
import { PLACE_SETTLE_MS } from "./useSheetHostPorts";
import { useSheetShell, type SheetShell, type SheetTools } from "./useSheetShell";

const id = (name: string) => `[data-testid="${name}"]`;
let w: VueWrapper | null = null;

beforeEach(() => {
  let frame = 0;
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
    queueMicrotask(() => cb(0));
    return ++frame;
  });
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(800);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
});

afterEach(() => {
  w?.unmount();
  w = null;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function settle() {
  for (let i = 0; i < 8; i++) {
    await flushPromises();
    await nextTick();
  }
}

async function open(o: { tools?: SheetTools; host?: Partial<SheetShellPort>; slots?: Record<string, () => unknown> } = {}) {
  const sheets = [
    { name: "Jan", cells: [{ row: 0, col: 0, value: "Item" }, { row: 1, col: 0, value: "Pear" }, { row: 1, col: 1, value: 12 }, { row: 4, col: 2, value: "pear tree" }] },
    { name: "Feb", cells: [{ row: 0, col: 0, value: "Plum" }] },
  ];
  const memory = memoryShell(sheets, o.host);
  let shell!: SheetShell;
  const Host = defineComponent({
    setup() {
      shell = useSheetShell({
        host: memory.host,
        sheets: () => sheets.map((s) => ({ name: s.name })),
        emptySheet: (name) => ({ name }),
        showFormulas: () => undefined,
        context: () => Object.assign(recordingContext().ctx, { canvas: { width: 800, height: 600 } }) as never,
      });
      shell.attach(o.tools);
      return () => h(SheetEditor, { shell }, (o.slots ?? {}) as unknown as Slots);
    },
  });
  w = mount(Host, { attachTo: document.body });
  await settle();
  const grid = w.find(id("canvas-scroller"));
  const active = () => {
    const at = w!.find(".sel-active");
    return `${at.attributes("data-row")},${at.attributes("data-col")}`;
  };
  return { ...memory, shell, w: w!, grid, active };
}

describe("SheetEditor without tools", () => {
  it("opens the first sheet and shows the active cell", async () => {
    const t = await open();
    expect(t.seen.failed).toEqual([]);
    expect(t.w.find(id("canvas-sheet-loading")).exists()).toBe(false);
    expect(t.w.findAll(id("sheet-tab")).map((x) => x.text())).toEqual(["Jan", "Feb"]);
    expect(t.active()).toBe("0,0");
    expect(t.w.find(id("formula-name-box")).text()).toBe("A1");
    expect(t.w.find(id("formula-input")).element).toHaveProperty("value", "Item");
  });

  it("the formula row says how to edit, or that the file is busy or locked", async () => {
    const row = () => w!.find(".canvas-topbar").findAll("[data-testid^='canvas-']").map((c) => c.attributes("data-testid"));
    await open();
    expect(row()).toEqual(["canvas-chips", "canvas-edit-help"]);
    w!.unmount();
    await open({ host: { busy: () => true } });
    expect(row()).toEqual(["canvas-chips", "canvas-readonly", "canvas-edit-help"]);
    w!.unmount();
    await open({ host: { locked: () => true, lockShownElsewhere: () => false } });
    expect(row()).toEqual(["canvas-chips", "canvas-locked", "canvas-locked-tip"]);
    w!.unmount();
    await open({ host: { locked: () => true, lockShownElsewhere: () => true } });
    expect(row()).toEqual([]);
  });

  it("the keyboard selects; the place is reported", async () => {
    const t = await open();
    await t.grid.trigger("keydown", { key: "ArrowDown" });
    await t.grid.trigger("keydown", { key: "ArrowRight" });
    await settle();
    expect(t.active()).toBe("1,1");
    expect(t.w.find(id("formula-name-box")).text()).toBe("B2");
    await new Promise((r) => setTimeout(r, PLACE_SETTLE_MS + 20));
    expect(t.seen.places.at(-1)).toMatchObject({ kind: "cell", sheet: "Jan", range: "B2" });
  });

  it("half an emoji is not sent to the host, in a write or in a search: it would refuse the call", async () => {
    const t = await open();
    const [writes, finds] = [vi.spyOn(t.host.edit, "writeCells"), vi.spyOn(t.host.search, "find")];
    t.shell.sel.select(1, 1);
    await nextTick();
    await t.grid.trigger("keydown", { key: "7" });
    await settle();
    const input = t.w.find(id("canvas-cell-editor"));
    await input.setValue("a\ud83d\u{1f600}");
    await input.trigger("keydown", { key: "Enter" });
    await settle();
    expect(writes.mock.calls.map((c) => c[1][0].value)).toEqual(["a\u{1f600}"]);
    expect(t.read("Jan", 1, 1)).toBe("a\u{1f600}");
    await t.grid.trigger("keydown", { key: "f", ctrlKey: true });
    await settle();
    await t.w.find(id("canvas-find")).setValue("pear\ude00");
    await vi.waitFor(() => expect(finds).toHaveBeenCalled());
    expect(finds.mock.calls.at(-1)![1]).toBe("pear");
  });

  it("a typed value is written with Enter, and undone", async () => {
    const t = await open();
    t.shell.sel.select(1, 1);
    await nextTick();
    await t.grid.trigger("keydown", { key: "7" });
    await settle();
    const input = t.w.find(id("canvas-cell-editor"));
    expect(input.element).toHaveProperty("value", "7");
    await input.setValue("75");
    await input.trigger("keydown", { key: "Enter" });
    await settle();
    expect(t.read("Jan", 1, 1)).toBe("75");
    expect(t.seen.edited).toEqual(["Jan!1,1=75"]);
    expect(t.w.find(id("canvas-cell-editor")).exists()).toBe(false);
    expect(t.active()).toBe("2,1");

    await t.grid.trigger("keydown", { key: "z", ctrlKey: true });
    await settle();
    expect(t.read("Jan", 1, 1)).toBe("12");
  });

  it("another sheet starts at A1 and is remembered; the open cell is written to its own sheet", async () => {
    const t = await open();
    t.shell.sel.select(4, 2);
    await nextTick();
    await t.grid.trigger("keydown", { key: "x" });
    await settle();
    t.shell.activeSheetIndex.value = 1;
    await settle();
    expect(t.read("Jan", 4, 2)).toBe("x");
    expect(t.read("Feb", 4, 2)).toBe("");
    expect(t.active()).toBe("0,0");
    expect(t.savedSheet()).toBe(1);
    expect(t.w.find(id("formula-input")).element).toHaveProperty("value", "Plum");
  });

  it("a sheet name the file refuses, as someone else changed it, stays to be sent again and to be asked for", async () => {
    const t = await open();
    const change = vi.spyOn(t.host.edit, "changeSheets").mockRejectedValueOnce({ kind: "conflict", message: "changed" });
    await t.w.find(id("sheet-tab")).trigger("dblclick");
    await t.w.find(id("sheet-rename-input")).setValue("Sales");
    await t.w.find(id("sheet-rename-input")).trigger("keydown", { key: "Enter" });
    await settle();
    expect(t.w.find(id("sheet-rename-input")).element).toHaveProperty("value", "Sales");
    expect(t.shell.tabs.heldName.value).toEqual({ sheet: "Jan", name: "Sales" });
    expect(change).toHaveBeenCalledTimes(1);
    change.mockResolvedValueOnce({ fileVersion: "9", revisionId: null, active: "Sales", sheets: ["Sales", "Feb"].map((name) => ({ name, state: "visible", tabColor: null })) } as never);
    await t.w.find(id("sheet-rename-input")).trigger("keydown", { key: "Enter" });
    await settle();
    expect(change.mock.calls[1][0]).toEqual([{ kind: "rename", sheet: "Jan", to: "Sales" }]);
    expect(t.w.find(id("sheet-rename-input")).exists()).toBe(false);
    expect(t.shell.tabs.heldName.value).toBeNull();
  });

  it("a sheet name refused after someone else's change goes only to the tab picked anew", async () => {
    const t = await open();
    await t.w.find(id("sheet-tab")).trigger("dblclick");
    await t.w.find(id("sheet-rename-input")).setValue("Sales");
    // The other writer deletes "Jan" and adds another sheet of that name in its place.
    await t.host.edit.writeCells("Jan", [{ row: 0, col: 0, value: "Another" }], "v1");
    const change = vi.spyOn(t.host.edit, "changeSheets").mockRejectedValueOnce({ kind: "conflict", message: "changed" });
    const enter = () => t.w.find(id("sheet-rename-input")).trigger("keydown", { key: "Enter" });
    await enter();
    await settle();
    await enter();
    await settle();
    expect(change).toHaveBeenCalledTimes(1);
    expect(t.w.find(id("sheet-rename-input")).element).toMatchObject({ value: "Sales", readOnly: true });
    expect(t.w.find(`${id("sheet-tab")} ${id("sheet-rename-input")}`).exists()).toBe(false);
    change.mockResolvedValueOnce({ fileVersion: "9", revisionId: null, active: "Sales", sheets: ["Jan", "Sales"].map((name) => ({ name, state: "visible", tabColor: null })) } as never);
    await t.w.findAll(id("sheet-tab"))[1].trigger("dblclick");
    await settle();
    await enter();
    await settle();
    expect(change.mock.calls[1][0]).toEqual([{ kind: "rename", sheet: "Feb", to: "Sales" }]);
    expect(t.shell.tabs.heldName.value).toBeNull();
  });

  it("an own change of a cell does not take the name box from its tab", async () => {
    const t = await open();
    await t.w.find(id("sheet-tab")).trigger("dblclick");
    await t.w.find(id("sheet-rename-input")).setValue("Sales");
    await t.shell.editor.send((base) => t.host.edit.writeCells("Jan", [{ row: 0, col: 0, value: "Mine" }], base));
    await settle();
    expect(t.w.find(`${id("sheet-tab")} ${id("sheet-rename-input")}`).element).toMatchObject({ value: "Sales", readOnly: false });
  });

  it("finds from the box and steps through the matches", async () => {
    const t = await open();
    await t.grid.trigger("keydown", { key: "f", ctrlKey: true });
    await settle();
    await t.w.find(id("canvas-find")).setValue("pear");
    await settle();
    expect(t.shell.find.matches.value).toEqual([{ row: 1, col: 0 }, { row: 4, col: 2 }]);
    await t.w.find(id("canvas-find-next")).trigger("click");
    await settle();
    const first = t.active();
    await t.w.find(id("canvas-find-next")).trigger("click");
    await settle();
    expect([first, t.active()].sort()).toEqual(["1,0", "4,2"]);
  });

  it("a busy file leaves a refused save shown, with its offer of a copy", async () => {
    const t = await open({ host: { refusalText: () => "This file cannot keep it" } });
    const refuse = (kind: string, message: string) => t.shell.editor.send(() => Promise.reject({ kind, message }));
    await refuse("invalid", "xls_edit_unsupported");
    const shown = () => [t.shell.notice.value, t.shell.refusedShown.value];
    expect(shown()).toEqual(["This file cannot keep it", true]);
    await refuse("busy", "");
    expect(shown()).toEqual(["This file cannot keep it", true]);
  });

  it("a legacy file shows the banner, and an edit only the notice", async () => {
    const saveCopy = vi.fn();
    const file = { ...memoryShell([]).host.file, editableFormat: () => false, name: () => "old.ods" };
    const t = await open({ host: { file, readOnlyFormat: () => true, saveCopy } });
    t.shell.sel.select(1, 1);
    await nextTick();
    await t.grid.trigger("keydown", { key: "7" });
    await settle();
    expect(t.w.find(id("canvas-cell-editor")).exists()).toBe(false);
    expect(t.w.find(id("canvas-notice")).text()).toContain("canvas_legacy_save_as");
    t.shell.saveCopy();
    expect(saveCopy).toHaveBeenCalledWith({ sheet: 0, row: 1, col: 1 });
  });
});

describe("SheetEditor with tools", () => {
  /** Tools that note a key and take it when `takes` names them. */
  function noting(key: string, takes: string) {
    const asked: string[] = [];
    const tool = (name: string) => ({
      handleKey: (e: KeyboardEvent) => {
        if (e.key !== key) return false;
        asked.push(name);
        return name === takes;
      },
    });
    const keys = { validation: tool("validation"), sortFilter: tool("sortFilter"), drawings: tool("drawings"), spill: tool("spill"), cellActions: tool("cellActions"), editOps: tool("editOps") };
    return { asked, keys };
  }
  const ORDER = ["validation", "sortFilter", "drawings", "spill", "cellActions", "editOps"];

  for (const key of ["Delete", "Escape"]) {
    for (const takes of ORDER) {
      it(`${key}: ${takes} takes it after those before it, and nothing after it sees it`, async () => {
        const { asked, keys } = noting(key, takes);
        const t = await open({ tools: { keys } });
        t.shell.sel.selectRect({ firstRow: 1, lastRow: 2, firstCol: 1, lastCol: 2 });
        await nextTick();
        await t.grid.trigger("keydown", { key });
        await settle();
        expect(asked).toEqual(ORDER.slice(0, ORDER.indexOf(takes) + 1));
        expect(t.read("Jan", 1, 1)).toBe("12");
        expect(t.shell.sel.isRange.value).toBe(true);
      });
    }
  }

  it("Delete and Escape reach the grid when no tool takes them", async () => {
    const del = noting("Delete", "");
    const t = await open({ tools: { keys: del.keys } });
    t.shell.sel.select(1, 1);
    await nextTick();
    await t.grid.trigger("keydown", { key: "Delete" });
    await settle();
    expect(del.asked).toEqual(ORDER);
    expect(t.read("Jan", 1, 1)).toBe("");
    t.shell.sel.selectRect({ firstRow: 1, lastRow: 2, firstCol: 1, lastCol: 2 });
    await t.grid.trigger("keydown", { key: "Escape" });
    expect(t.shell.sel.isRange.value).toBe(false);
  });

  it("the menu of a locked file has no row that only an edit could use", async () => {
    const rows = async (locked: boolean) => {
      const t = await open({ host: { locked: () => locked } });
      await t.grid.trigger("keydown", { key: "F10", shiftKey: true });
      const ids = t.seen.menus[0].items?.map((i) => i.id) ?? [];
      w?.unmount();
      return ids;
    };
    expect(await rows(false)).toContain("edit-cell");
    const locked = await rows(true);
    expect(locked).toContain("copy");
    expect(locked).not.toContain("edit-cell");
  });

  it("Shift+F10 opens the menu before any tool but the list validation", async () => {
    const { asked, keys } = noting("F10", "sortFilter");
    const extra = { id: "extra", label: "Extra", run: () => {} };
    const t = await open({ tools: { keys, menuItems: () => [extra] } });
    await t.grid.trigger("keydown", { key: "F10", shiftKey: true });
    await settle();
    expect(asked).toEqual(["validation"]);
    expect(t.seen.menus).toHaveLength(1);
    expect(t.seen.menus[0].items?.at(-1)?.id).toBe("extra");
  });

  it("draws the slots in their places", async () => {
    const names = ["bar", "chips", "dialogs-first", "find-extra", "dialogs", "notice-action", "overlay-back", "overlay-middle", "overlay-front", "dock", "footer-end"];
    const slots = Object.fromEntries(names.map((n) => [n, () => h("i", { "data-slot": n })]));
    const t = await open({ slots });
    t.shell.sel.selectRect({ firstRow: 1, lastRow: 2, firstCol: 1, lastCol: 2 });
    t.shell.find.open();
    t.shell.showNotice("a notice");
    await settle();
    const shown = [...t.w.element.querySelectorAll("[data-slot], .sel-range, .sel-active, [data-testid=canvas-scroller]")].map((e) => (e as HTMLElement).dataset.slot ?? (e.classList.contains("sel-range") ? "range" : e.classList.contains("sel-active") ? "active" : "grid"));
    expect(shown.filter((n, i) => n !== shown[i - 1] && n !== "chips")).toEqual([
      "bar", "dialogs-first", "find-extra", "dialogs", "notice-action", "grid", "overlay-back", "range", "overlay-middle", "active", "overlay-front", "dock", "footer-end",
    ]);
  });
});
