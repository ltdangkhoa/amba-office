// The sheet tab bar over a fake host port: tabs and the active one, add, rename with the host's
// name rule shown inline, the right-click menu, delete with the #REF! count (and a refusal the
// host takes), the sheet list with hidden marks, unhide and tab colour panels, a read-only file,
// the overflow arrows and the wheel, a drag that moves a tab, and the strings in vi.
import { afterEach, describe, expect, it, vi } from "vitest";
import { computed, defineComponent, h, nextTick, ref } from "vue";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import SheetTabBar from "./SheetTabBar.vue";
import type { SheetTabItem, SheetTabMenuRequest, SheetTabsPort } from "./sheetTabs";

const tab = (name: string, extra: Partial<SheetTabItem> = {}): SheetTabItem => ({ name, state: "visible", tabColor: null, ...extra });

function port(start: SheetTabItem[], over: Partial<SheetTabsPort> = {}) {
  const tabs = ref<SheetTabItem[]>(start);
  const active = ref(0);
  const readOnly = ref(false);
  const off = ref<string | undefined>(undefined);
  const names = computed(() => tabs.value.map((t) => t.name));
  const visible = computed(() => tabs.value.filter((t) => t.state === "visible"));
  const calls: unknown[][] = [];
  const call = (name: string) => (...args: unknown[]) => {
    calls.push([name, ...args]);
    return Promise.resolve(true);
  };
  const m: SheetTabsPort = {
    visible,
    hidden: computed(() => tabs.value.filter((t) => t.state === "hidden")),
    listed: computed(() => tabs.value.filter((t) => t.state !== "veryHidden")),
    names,
    activeName: computed(() => names.value[active.value]),
    canEdit: computed(() => !readOnly.value),
    editable: () => true,
    readOnly: () => readOnly.value,
    select: (name) => {
      calls.push(["select", name]);
      active.value = names.value.indexOf(name);
    },
    add: call("add"),
    insertAfter: call("insertAfter"),
    rename: call("rename"),
    remove: call("remove"),
    duplicate: call("duplicate"),
    move: call("move"),
    hide: call("hide"),
    unhide: call("unhide"),
    setColor: call("setColor"),
    position: (name) => names.value.indexOf(name),
    neighbourPosition: (name, dir) => {
      const vis = visible.value.map((t) => t.name);
      const to = vis[vis.indexOf(name) + dir];
      return to === undefined ? null : names.value.indexOf(to);
    },
    refErrorsIfDeleted: vi.fn(async () => ({ count: 2 })),
    offReason: () => off.value,
    nameProblem: (name, others) => (others.includes(name) ? `taken: ${name}` : name.includes("/") ? "bad char" : null),
    notice: vi.fn(),
    ...over,
  };
  return { m, tabs, active, readOnly, off, calls };
}

let wrapper: VueWrapper | null = null;
function mountBar(m: SheetTabsPort, props: Record<string, unknown> = {}) {
  wrapper = mount(SheetTabBar, { props: { model: m, ...props }, attachTo: document.body });
  return wrapper;
}
const tabOf = (w: VueWrapper, name: string) => w.findAll("[data-testid='sheet-tab']").find((t) => t.attributes("data-sheet") === name)!;
const lastMenu = (w: VueWrapper) => {
  const all = w.emitted("requestContextMenu") ?? [];
  return all[all.length - 1][0] as SheetTabMenuRequest;
};

afterEach(() => {
  wrapper?.unmount();
  wrapper = null;
});

describe("SheetTabBar", () => {
  it("shows the tabs with the active one raised and selects a clicked tab", async () => {
    const p = port([tab("Sheet1"), tab("Sheet2", { tabColor: "FF0000" }), tab("Secret", { state: "hidden" })]);
    const w = mountBar(p.m);
    expect(w.findAll("[data-testid='sheet-tab']").map((t) => t.attributes("data-sheet"))).toEqual(["Sheet1", "Sheet2"]);
    expect(tabOf(w, "Sheet1").classes()).toContain("active");
    expect(tabOf(w, "Sheet1").attributes("aria-selected")).toBe("true");
    expect(tabOf(w, "Sheet2").classes()).toContain("colored");
    expect(tabOf(w, "Sheet2").attributes("style")).toContain("--sheet-tab-color: #FF0000");
    await tabOf(w, "Sheet2").trigger("click");
    expect(p.calls).toContainEqual(["select", "Sheet2"]);
    expect(tabOf(w, "Sheet2").classes()).toContain("active");
    expect(w.emitted("focusGrid")).toHaveLength(1);
    await w.get("[data-testid='sheet-add']").trigger("click");
    expect(p.calls).toContainEqual(["add"]);
    expect(w.get("[data-testid='sheet-add']").attributes("aria-label")).toBe("New sheet");
  });

  it("renames in place with the host's rule shown inline; Enter saves, Esc cancels", async () => {
    const p = port([tab("Sheet1"), tab("Sheet2")]);
    const w = mountBar(p.m);
    await tabOf(w, "Sheet1").trigger("dblclick");
    const input = w.get("[data-testid='sheet-rename-input']");
    await input.setValue("Sheet2");
    expect(w.get("[data-testid='sheet-rename-problem']").text()).toBe("taken: Sheet2");
    expect(input.classes()).toContain("invalid");
    await input.trigger("keydown", { key: "Enter" });
    expect(p.calls.some((c) => c[0] === "rename")).toBe(false);
    await input.setValue("Doanh thu");
    expect(w.find("[data-testid='sheet-rename-problem']").exists()).toBe(false);
    await input.trigger("keydown", { key: "Enter" });
    expect(p.calls).toContainEqual(["rename", "Sheet1", "Doanh thu"]);
    expect(w.find("[data-testid='sheet-rename-input']").exists()).toBe(false);
    await tabOf(w, "Sheet2").trigger("dblclick");
    await w.get("[data-testid='sheet-rename-input']").trigger("keydown", { key: "Escape" });
    expect(w.find("[data-testid='sheet-rename-input']").exists()).toBe(false);
  });

  describe("a new name the file does not take", () => {
    const BOX = "[data-testid='sheet-rename-input']";
    const box = (w: VueWrapper) => w.get(BOX).element as HTMLInputElement;
    /** A bar whose renames are answered by hand; `held` is the text the host has to keep. */
    function refusing(over: Partial<SheetTabsPort> = {}) {
      const answers: ((ok: boolean) => void)[] = [];
      const file = ref("a");
      const mark = ref("1");
      const held = vi.fn();
      const p = port([tab("Sheet1"), tab("Sheet2")], { fileKey: () => file.value, sheetsMark: () => mark.value, holdName: held, ...over });
      const rename = vi.fn((..._: unknown[]) => new Promise<boolean>((r) => answers.push(r)));
      p.m.rename = rename;
      return { ...p, rename, file, mark, held, answer: async (ok: boolean) => (answers.shift()!(ok), flushPromises()) };
    }
    async function type(w: VueWrapper, sheet: string, text: string) {
      await tabOf(w, sheet).trigger("dblclick");
      await w.get(BOX).setValue(text);
      await w.get(BOX).trigger("keydown", { key: "Enter" });
    }

    it("stays in its box, which closes only after a yes, and is sent again with Enter", async () => {
      const p = refusing();
      const w = mountBar(p.m);
      await type(w, "Sheet1", "Sales");
      // The keys go on to the grid at once, as before; the box waits for the answer.
      expect(w.emitted("focusGrid")).toHaveLength(1);
      expect([box(w).value, box(w).readOnly]).toEqual(["Sales", true]);
      await w.get(BOX).trigger("keydown", { key: "Enter" });
      await w.get(BOX).trigger("blur");
      expect(p.rename).toHaveBeenCalledTimes(1);
      await p.answer(false);
      expect([box(w).value, box(w).readOnly]).toEqual(["Sales", false]);
      expect(p.held).toHaveBeenLastCalledWith({ sheet: "Sheet1", name: "Sales" });
      // Leaving it sends nothing by itself.
      await w.get(BOX).trigger("blur");
      expect(p.rename).toHaveBeenCalledTimes(1);
      await w.get(BOX).trigger("keydown", { key: "Enter" });
      expect(p.rename.mock.calls).toEqual([["Sheet1", "Sales"], ["Sheet1", "Sales"]]);
      await p.answer(true);
      expect(w.find(BOX).exists()).toBe(false);
      expect(p.held).toHaveBeenLastCalledWith(null);
    });

    it("does not stop work on other sheets, and another rename leads back to it", async () => {
      const p = refusing();
      const w = mountBar(p.m);
      await type(w, "Sheet1", "Sales");
      await p.answer(false);
      box(w).blur();
      await tabOf(w, "Sheet2").trigger("click");
      expect(p.calls).toContainEqual(["select", "Sheet2"]);
      await tabOf(w, "Sheet2").trigger("dblclick");
      await flushPromises();
      expect([w.findAll(BOX).length, box(w).value, document.activeElement === box(w)]).toEqual([1, "Sales", true]);
      await w.get(BOX).trigger("keydown", { key: "Escape" });
      expect(w.find(BOX).exists()).toBe(false);
      expect(p.held).toHaveBeenLastCalledWith(null);
    });

    it("can still be read and copied when its sheet is gone, and is sent nowhere", async () => {
      const p = refusing();
      const w = mountBar(p.m);
      await type(w, "Sheet1", "Sales");
      p.tabs.value = [tab("Theirs"), tab("Sheet2")];
      await p.answer(false);
      expect([box(w).value, box(w).readOnly]).toEqual(["Sales", true]);
      expect(w.get("[data-testid='sheet-rename-lost']").text()).toContain("Not renamed");
      await w.get(BOX).trigger("keydown", { key: "Enter" });
      expect(p.rename).toHaveBeenCalledTimes(1);
      expect(box(w).value).toBe("Sales");
      await w.get(BOX).trigger("keydown", { key: "Escape" });
      expect(w.find(BOX).exists()).toBe(false);
    });

    // Someone else's change: the tabs they left, and what stands under the name the box was opened for.
    it.each<[string, SheetTabItem[]]>([
      ["reordered", [tab("Sheet2"), tab("Sheet1")]],
      ["renamed, and the old name given to another sheet", [tab("Sheet1"), tab("Theirs")]],
      ["renamed", [tab("Theirs"), tab("Sheet2")]],
      ["deleted", [tab("Sheet2")]],
      ["deleted, with a new one of the same name in its place", [tab("Sheet1"), tab("Sheet2")]],
    ])("goes to no sheet by itself when the sheets were %s elsewhere", async (_what, after) => {
      const p = refusing();
      const w = mountBar(p.m);
      await type(w, "Sheet1", "Sales");
      await p.answer(false);
      p.tabs.value = after;
      p.mark.value = "2";
      await nextTick();
      expect([w.findAll(BOX).length, box(w).value, box(w).readOnly]).toEqual([1, "Sales", true]);
      expect(w.find(`[data-testid='sheet-tab'] ${BOX}`).exists()).toBe(false);
      await w.get(BOX).trigger("keydown", { key: "Enter" });
      await w.get(BOX).trigger("blur");
      expect(p.rename).toHaveBeenCalledTimes(1);
      expect(p.held).toHaveBeenLastCalledWith({ sheet: "Sheet1", name: "Sales" });
      // The tab the user picks gets it, and only Enter sends it.
      const picked = after[after.length - 1].name;
      await tabOf(w, picked).trigger("dblclick");
      expect([tabOf(w, picked).find(BOX).exists(), box(w).value, box(w).readOnly]).toEqual([true, "Sales", false]);
      await w.get(BOX).trigger("blur");
      expect(p.rename).toHaveBeenCalledTimes(1);
      await w.get(BOX).trigger("keydown", { key: "Enter" });
      expect(p.rename).toHaveBeenLastCalledWith(picked, "Sales");
    });

    it("is not sent to a sheet that took the place while it was typed or on its way", async () => {
      const p = refusing();
      const w = mountBar(p.m);
      await tabOf(w, "Sheet1").trigger("dblclick");
      await w.get(BOX).setValue("Sales");
      p.mark.value = "2";
      await w.get(BOX).trigger("keydown", { key: "Enter" });
      expect([p.rename.mock.calls.length, box(w).value, box(w).readOnly]).toEqual([0, "Sales", true]);
      await tabOf(w, "Sheet1").trigger("dblclick");
      await flushPromises();
      await w.get(BOX).trigger("keydown", { key: "Enter" });
      p.mark.value = "3";
      await p.answer(false);
      await w.get(BOX).trigger("keydown", { key: "Enter" });
      expect([p.rename.mock.calls.length, box(w).value]).toEqual([1, "Sales"]);
    });

    it("does not come back to a tab of the same name that was away for a moment", async () => {
      const p = refusing();
      const w = mountBar(p.m);
      await type(w, "Sheet1", "Sales");
      await p.answer(false);
      p.tabs.value = [tab("Sheet2")];
      await nextTick();
      p.tabs.value = [tab("Sheet1"), tab("Sheet2")];
      await nextTick();
      await w.get(BOX).trigger("keydown", { key: "Enter" });
      expect([p.rename.mock.calls.length, tabOf(w, "Sheet1").find(BOX).exists()]).toEqual([1, false]);
    });

    it("is sent by nobody when the bar goes away, and is let go when its write still ends well", async () => {
      const p = refusing();
      const w = mountBar(p.m);
      await tabOf(w, "Sheet1").trigger("dblclick");
      await w.get(BOX).setValue("Sales");
      const el = box(w);
      el.focus();
      w.unmount();
      el.dispatchEvent(new FocusEvent("blur"));
      expect(p.rename).not.toHaveBeenCalled();
      expect(p.held).toHaveBeenLastCalledWith({ sheet: "Sheet1", name: "Sales" });
      const v = mountBar(p.m);
      await type(v, "Sheet1", "Later");
      v.unmount();
      await p.answer(true);
      expect(p.held).toHaveBeenLastCalledWith(null);
    });

    it("never goes into another file, and a write that fails with an error keeps it too", async () => {
      const p = refusing();
      const w = mountBar(p.m);
      await type(w, "Sheet1", "Sales");
      p.file.value = "b";
      await nextTick();
      expect(w.find(BOX).exists()).toBe(false);
      p.held.mockClear();
      await p.answer(false);
      expect(w.find(BOX).exists()).toBe(false);
      expect(p.held).not.toHaveBeenCalled();
    });
  });

  it("asks the host for the menu on right-click; its items run on the model", async () => {
    const p = port([tab("Sheet1"), tab("Sheet2"), tab("Hid", { state: "hidden" })]);
    const w = mountBar(p.m);
    await tabOf(w, "Sheet2").trigger("contextmenu", { clientX: 40, clientY: 400 });
    const menu = lastMenu(w);
    expect(menu).toMatchObject({ x: 40, y: 400, sheet: "Sheet2" });
    expect(menu.items.map((i) => i.id)).toEqual(["sheet-insert", "sheet-rename", "sheet-duplicate", "sheet-delete", "sheet-move-left", "sheet-move-right", "sheet-hide", "sheet-unhide", "sheet-color"]);
    expect(menu.items.find((i) => i.id === "sheet-move-right")!.disabled).toBe(true);
    expect(menu.items[0].label).toBe("Insert sheet");
    menu.items.find((i) => i.id === "sheet-insert")!.run();
    menu.items.find((i) => i.id === "sheet-duplicate")!.run();
    menu.items.find((i) => i.id === "sheet-move-left")!.run();
    menu.items.find((i) => i.id === "sheet-hide")!.run();
    expect(p.calls).toEqual(expect.arrayContaining([["insertAfter", "Sheet2"], ["duplicate", "Sheet2"], ["move", "Sheet2", 0], ["hide", "Sheet2"]]));
    menu.items.find((i) => i.id === "sheet-color")!.run();
    await nextTick();
    await w.get("[data-testid='sheet-color'][data-color='00B050']").trigger("click");
    expect(p.calls).toContainEqual(["setColor", "Sheet2", "00B050"]);
    lastMenu(w).items.find((i) => i.id === "sheet-unhide")!.run();
    await nextTick();
    await w.get("[data-testid='sheet-unhide-item']").trigger("click");
    expect(p.calls).toContainEqual(["unhide", "Hid"]);
  });

  it("greys hide, unhide and tab colour with the host's reason", async () => {
    const p = port([tab("Sheet1"), tab("Sheet2"), tab("Hid", { state: "hidden" })]);
    p.off.value = "not in this format";
    const w = mountBar(p.m);
    await tabOf(w, "Sheet1").trigger("contextmenu");
    const items = lastMenu(w).items;
    for (const id of ["sheet-hide", "sheet-unhide", "sheet-color"]) expect(items.find((i) => i.id === id)).toMatchObject({ disabled: true, hint: "not in this format" });
    await w.get("[data-testid='sheet-list-btn']").trigger("click");
    const hidden = w.findAll("[data-testid='sheet-list-item']").find((i) => i.attributes("data-sheet") === "Hid")!;
    expect(hidden.attributes("disabled")).toBeDefined();
    expect(hidden.attributes("title")).toBe("not in this format");
  });

  it("confirms a delete with the #REF! count; a refusal the host takes closes the panel", async () => {
    const p = port([tab("Sheet1"), tab("Sheet2")]);
    const w = mountBar(p.m);
    await tabOf(w, "Sheet1").trigger("contextmenu");
    lastMenu(w).items.find((i) => i.id === "sheet-delete")!.run();
    await nextTick();
    expect(w.get("[data-testid='sheet-delete-refs']").text()).toBe("Checking formulas…");
    expect(w.get("[data-testid='sheet-delete-ok']").attributes("disabled")).toBeDefined();
    await flushPromises();
    expect(w.get("[data-testid='sheet-delete-title']").text()).toBe("Delete sheet “Sheet1”?");
    expect(w.get("[data-testid='sheet-delete-refs']").text()).toBe("2 formulas or names that use it will show #REF!.");
    await w.get("[data-testid='sheet-delete-ok']").trigger("click");
    expect(p.calls).toContainEqual(["remove", "Sheet1"]);
    expect(w.find("[data-testid='sheet-panel']").exists()).toBe(false);

    const taken = vi.fn((code: string) => code.startsWith("xls"));
    const q = port([tab("A"), tab("B")], { refErrorsIfDeleted: async () => ({ refused: "xls_edit_unsupported: sheet" }), takeRefusal: taken });
    wrapper!.unmount();
    const w2 = mountBar(q.m);
    await tabOf(w2, "A").trigger("contextmenu");
    lastMenu(w2).items.find((i) => i.id === "sheet-delete")!.run();
    await flushPromises();
    expect(taken).toHaveBeenCalledWith("xls_edit_unsupported: sheet");
    expect(w2.find("[data-testid='sheet-panel']").exists()).toBe(false);

    const r = port([tab("A"), tab("B")], { refErrorsIfDeleted: async () => ({ refused: "locked" }) });
    w2.unmount();
    const w3 = mountBar(r.m);
    await tabOf(w3, "A").trigger("contextmenu");
    lastMenu(w3).items.find((i) => i.id === "sheet-delete")!.run();
    await flushPromises();
    expect(w3.get("[data-testid='sheet-delete-refs']").text()).toBe("Cannot delete: locked");
    expect(w3.get("[data-testid='sheet-delete-ok']").attributes("disabled")).toBeDefined();
  });

  it("keeps the last visible sheet: delete and hide tell the host instead", async () => {
    const p = port([tab("Only"), tab("Hid", { state: "hidden" })]);
    const w = mountBar(p.m);
    await tabOf(w, "Only").trigger("contextmenu");
    const items = lastMenu(w).items;
    expect(items.find((i) => i.id === "sheet-delete")!.disabled).toBe(true);
    items.find((i) => i.id === "sheet-delete")!.run();
    items.find((i) => i.id === "sheet-hide")!.run();
    await flushPromises();
    expect(p.m.notice).toHaveBeenCalledWith("deleteLast");
    expect(p.m.notice).toHaveBeenCalledWith("hideLast");
  });

  it("lists every sheet with hidden marks, never the very hidden ones", async () => {
    const p = port([tab("Sheet1"), tab("Hid", { state: "hidden" }), tab("Deep", { state: "veryHidden" })]);
    const w = mountBar(p.m);
    await w.get("[data-testid='sheet-list-btn']").trigger("click");
    expect(w.get("[data-testid='sheet-list-btn']").classes()).toContain("on");
    const items = w.findAll("[data-testid='sheet-list-item']");
    expect(items.map((i) => i.attributes("data-sheet"))).toEqual(["Sheet1", "Hid"]);
    expect(items[1].text()).toContain("hidden");
    expect(items[1].classes()).toContain("sheet-hidden");
    expect(w.text()).not.toContain("very hidden");
    await items[1].trigger("click");
    expect(p.calls).toContainEqual(["unhide", "Hid"]);
  });

  it("is read-only while another writer has the file, with the host's tip", async () => {
    const p = port([tab("Sheet1"), tab("Sheet2")]);
    p.readOnly.value = true;
    const w = mountBar(p.m, { busyTip: "An agent is writing." });
    expect(w.get("[data-testid='sheet-tabbar']").classes()).toContain("read-only");
    expect(w.get("[data-testid='sheet-tabbar-busy']").text()).toBe("Read-only");
    expect(w.get("[data-testid='sheet-tabs-help']").attributes("data-help")).toBe("An agent is writing.");
    expect(w.get("[data-testid='sheet-add']").attributes("disabled")).toBeDefined();
    await tabOf(w, "Sheet1").trigger("dblclick");
    expect(w.find("[data-testid='sheet-rename-input']").exists()).toBe(false);
    await tabOf(w, "Sheet1").trigger("contextmenu");
    expect(lastMenu(w).items.every((i) => i.disabled)).toBe(true);
  });

  it("scrolls the tabs with the arrows and the wheel, and swallows the bar's pointer events", async () => {
    const p = port(Array.from({ length: 15 }, (_, i) => tab(`Sheet${i + 1}`)));
    const w = mountBar(p.m);
    const strip = w.get("[data-testid='sheet-strip']").element as HTMLElement;
    let left = 0;
    Object.defineProperty(strip, "scrollWidth", { configurable: true, get: () => 1500 });
    Object.defineProperty(strip, "clientWidth", { configurable: true, get: () => 400 });
    Object.defineProperty(strip, "scrollLeft", { configurable: true, get: () => left, set: (v: number) => (left = v) });
    strip.dispatchEvent(new Event("scroll"));
    await nextTick();
    const right = w.get("[data-testid='sheet-scroll-right']");
    expect((right.element as HTMLElement).style.display).not.toBe("none");
    expect(w.get("[data-testid='sheet-scroll-left']").attributes("disabled")).toBeDefined();
    await right.trigger("click");
    expect(left).toBe(280);
    const wheel = new WheelEvent("wheel", { deltaY: 100, bubbles: true, cancelable: true });
    w.get("[data-testid='sheet-tabbar']").element.dispatchEvent(wheel);
    expect(wheel.defaultPrevented).toBe(true);
    expect(left).toBe(380);
    let reached = false;
    document.body.addEventListener("pointerdown", () => (reached = true), { once: true });
    w.get("[data-testid='sheet-tabbar']").element.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    expect(reached).toBe(false);
  });

  it("moves a dragged tab to the slot under the pointer", async () => {
    const p = port([tab("A"), tab("B"), tab("C")]);
    const w = mountBar(p.m);
    const els = w.findAll("[data-testid='sheet-tab']").map((t) => t.element as HTMLElement);
    els.forEach((el, i) => vi.spyOn(el, "getBoundingClientRect").mockReturnValue({ left: i * 80, right: 80 + i * 80, width: 80, top: 0, bottom: 26, height: 26, x: i * 80, y: 0, toJSON: () => ({}) }));
    const pe = (type: string, x: number) => Object.assign(new MouseEvent(type, { bubbles: true, clientX: x, button: 0 }), { pointerId: 1 });
    els[0].dispatchEvent(pe("pointerdown", 10));
    window.dispatchEvent(pe("pointermove", 230));
    await nextTick();
    expect(w.find("[data-testid='sheet-drop-line']").exists()).toBe(true);
    expect(tabOf(w, "A").classes()).toContain("dragging");
    window.dispatchEvent(pe("pointerup", 230));
    await nextTick();
    expect(p.calls).toContainEqual(["move", "A", 2]);
    expect(w.find("[data-testid='sheet-drop-line']").exists()).toBe(false);
  });

  it("speaks the provided locale", () => {
    const p = port([tab("Sheet1"), tab("Sheet2")]);
    const Root = defineComponent({
      setup() {
        provideOfficeI18n("vi");
        return () => h(SheetTabBar, { model: p.m });
      },
    });
    wrapper = mount(Root, { attachTo: document.body });
    expect(wrapper.get("[data-testid='sheet-add']").attributes("aria-label")).toBe("Trang tính mới");
    expect(wrapper.get("[data-testid='sheet-tabs-help']").attributes("data-help")).toContain("Nhấp đúp vào tab");
  });
});
