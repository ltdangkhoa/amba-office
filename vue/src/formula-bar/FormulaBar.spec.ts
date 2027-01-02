// The formula bar over plain props: read-only by default (nothing emitted), the edit session's
// hand-off to the host (begin on focus, input, Enter/Tab/F4/Esc and ↑/↓ with the list open, caret
// keys and composition kept in the box), ✓/✗, the coloured mirror, the dimmed spill text, the
// chevron and the drag, the Name box jump, vi strings, and the class hooks.
import { afterEach, describe, expect, it } from "vitest";
import { defineComponent, h, nextTick } from "vue";
import { mount, type VueWrapper } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import FormulaBar from "./FormulaBar.vue";
import { parseCellAddress } from "./formulaBar";

let w: VueWrapper | null = null;
afterEach(() => {
  w?.unmount();
  w = null;
});

function bar(props: Record<string, unknown> = {}) {
  w = mount(FormulaBar, { props: { coordinate: "B3", value: "=B2/4", ...props }, attachTo: document.body });
  return w;
}
const box = (x: VueWrapper) => x.get<HTMLTextAreaElement>("[data-testid='formula-input']");
function key(x: VueWrapper, k: string, extra: KeyboardEventInit = {}) {
  const ev = new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...extra });
  box(x).element.dispatchEvent(ev);
  return ev;
}
const keys = (x: VueWrapper) => (x.emitted("key") ?? []).map((a) => (a[0] as KeyboardEvent).key);

describe("FormulaBar", () => {
  it("is read-only by default and emits nothing on focus, typing, keys or a Name box click", async () => {
    const x = bar();
    expect(box(x).element.readOnly).toBe(true);
    expect(box(x).element.value).toBe("=B2/4");
    box(x).element.focus();
    await box(x).trigger("input");
    key(x, "Enter");
    await x.get("[data-testid='formula-name-box']").trigger("click");
    expect(x.emitted()).not.toHaveProperty("begin");
    expect(x.emitted()).not.toHaveProperty("input");
    expect(x.emitted()).not.toHaveProperty("key");
    expect(x.find("[data-testid='formula-name-input']").exists()).toBe(false);
    expect(x.find("[data-testid='formula-commit']").exists()).toBe(false);
    expect(x.get("[data-testid='formula-name-box']").text()).toBe("B3");
  });

  it("a focus in an editable box asks to begin; Esc goes to the host even before the session", async () => {
    const x = bar({ editable: true });
    box(x).element.focus();
    expect(x.emitted("begin")).toHaveLength(1);
    expect(box(x).element.classList).toContain("editable");
    key(x, "Escape");
    key(x, "Enter");
    expect(keys(x)).toEqual(["Escape"]);
  });

  it("while the committed text is checked every key goes to the host", () => {
    const x = bar({ editable: true, editing: true, checking: true });
    for (const k of ["a", "ArrowLeft", "Delete", "F2", "Enter"]) key(x, k);
    expect(keys(x)).toEqual(["a", "ArrowLeft", "Delete", "F2", "Enter"]);
  });

  it("while editing: input goes to the host; Enter, Tab, F4, Esc go to the host; caret keys and composition stay in the box", async () => {
    const x = bar({ editable: true, editing: true });
    expect(box(x).element.readOnly).toBe(false);
    expect(box(x).element.classList).toContain("editing");
    box(x).element.focus();
    expect(x.emitted()).not.toHaveProperty("begin");
    await box(x).setValue("=B2/5");
    expect(x.emitted("input")?.at(-1)).toEqual(["=B2/5"]);
    for (const k of ["Enter", "Tab", "F4", "Escape", "ArrowLeft", "ArrowDown", "Home", "a"]) key(x, k);
    key(x, "Enter", { altKey: true });
    expect(keys(x)).toEqual(["Enter", "Tab", "F4", "Escape", "Enter"]);
    // An IME composition is the browser's: the bar neither stops nor reports it, the input event is the draft.
    box(x).element.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
    box(x).element.value = "=B2/5ệ";
    box(x).element.dispatchEvent(new InputEvent("input", { bubbles: true, isComposing: true }));
    box(x).element.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true, data: "ệ" }));
    expect(x.emitted("input")?.at(-1)).toEqual(["=B2/5ệ"]);
    // The pointer in the box (point mode / caret) and a blur are reported.
    box(x).element.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    expect(x.emitted("pointer")).toHaveLength(1);
    box(x).element.blur();
    expect(x.emitted("blur")).toHaveLength(1);
  });

  it("↑/↓ go to the host only while the function list is open", async () => {
    const x = bar({ editable: true, editing: true, listOpen: true });
    key(x, "ArrowUp");
    key(x, "ArrowDown");
    expect(keys(x)).toEqual(["ArrowUp", "ArrowDown"]);
    await x.setProps({ listOpen: false });
    key(x, "ArrowDown");
    expect(keys(x)).toEqual(["ArrowUp", "ArrowDown"]);
  });

  it("✓ commits, ✗ cancels, neither takes the focus", async () => {
    const x = bar({ editable: true, editing: true });
    const ok = x.get("[data-testid='formula-commit']");
    const no = x.get("[data-testid='formula-cancel']");
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    ok.element.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
    await ok.trigger("click");
    await no.trigger("click");
    expect(x.emitted("commit")).toHaveLength(1);
    expect(x.emitted("cancel")).toHaveLength(1);
    expect(ok.classes()).toEqual(expect.arrayContaining(["formula-btn", "ok"]));
    expect(ok.attributes("aria-label")).toBe("Enter (save the cell)");
    expect(no.attributes("title")).toBe("Cancel (Esc)");
  });

  it("draws the coloured runs in a mirror under a transparent box while editing", async () => {
    const runs = [
      { text: "=", color: null },
      { text: "B2", color: "#1f77b4" },
      { text: "/4", color: null },
    ];
    const x = bar({ editable: true, editing: true, runs });
    const mirror = x.get("[data-testid='formula-mirror']");
    expect(mirror.text()).toBe("=B2/4");
    expect(mirror.findAll("span")[1].attributes("style")).toContain("color");
    expect(mirror.classes()).toEqual(expect.arrayContaining(["formula-input", "formula-mirror"]));
    expect(x.get(".formula-input-wrapper").classes()).toContain("colored");
    expect(box(x).classes()).toContain("ao:text-transparent");
    expect(box(x).classes()).not.toContain("ao:bg-muted");
    await x.setProps({ editing: false });
    expect(x.find("[data-testid='formula-mirror']").exists()).toBe(false);
    expect(x.get(".formula-input-wrapper").classes()).not.toContain("colored");
  });

  it("greys a spill's anchor formula only while not editing", async () => {
    const x = bar({ dimmed: true });
    expect(box(x).attributes("data-dimmed")).toBe("1");
    expect(box(x).classes()).toEqual(expect.arrayContaining(["dimmed", "ao:text-muted-foreground"]));
    await x.setProps({ editable: true, editing: true });
    expect(box(x).attributes("data-dimmed")).toBeUndefined();
    expect(box(x).classes()).not.toContain("dimmed");
  });

  it("the chevron expands to five wrapped lines and back; the bottom edge drags taller", async () => {
    const x = bar();
    expect(box(x).attributes("wrap")).toBe("off");
    expect(box(x).element.style.height).toBe("28px");
    expect(box(x).classes()).toEqual(expect.arrayContaining(["ao:whitespace-pre", "ao:overflow-x-auto", "ao:leading-[18px]"]));
    const chevron = x.get("[data-testid='formula-expand']");
    expect(chevron.attributes("aria-label")).toBe("Expand formula bar");
    await chevron.trigger("click");
    expect(x.get(".formula-bar").classes()).toContain("expanded");
    expect(box(x).attributes("wrap")).toBe("soft");
    expect(box(x).element.style.height).toBe("98px");
    expect(box(x).classes()).toEqual(expect.arrayContaining(["ao:whitespace-pre-wrap", "ao:overflow-y-auto"]));
    expect(chevron.attributes("aria-expanded")).toBe("true");
    expect(chevron.attributes("aria-label")).toBe("Collapse formula bar");
    await chevron.trigger("click");
    expect(box(x).element.style.height).toBe("28px");
    x.get("[data-testid='formula-resize']").element.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, cancelable: true, clientY: 40 }));
    window.dispatchEvent(new MouseEvent("pointermove", { clientY: 140 }));
    window.dispatchEvent(new MouseEvent("pointerup"));
    await nextTick();
    expect(box(x).element.style.height).toBe("128px");
    expect(box(x).attributes("wrap")).toBe("soft");
    // Dragged back up past half a line: collapsed again.
    x.get("[data-testid='formula-resize']").element.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, cancelable: true, clientY: 140 }));
    window.dispatchEvent(new MouseEvent("pointermove", { clientY: 0 }));
    window.dispatchEvent(new MouseEvent("pointerup"));
    await nextTick();
    expect(box(x).element.style.height).toBe("28px");
    expect(x.get(".formula-bar").classes()).not.toContain("expanded");
  });

  it("navigable: the Name box takes an address, a bad one is marked, Enter jumps (0-based), Esc cancels", async () => {
    const x = bar({ navigable: true });
    const nameBox = x.get("[data-testid='formula-name-box']");
    expect(nameBox.classes()).toEqual(expect.arrayContaining(["cell-coord-box", "navigable"]));
    expect(nameBox.attributes("title")).toBe("Type a cell address such as B12 and press Enter to go there");
    await nameBox.trigger("click");
    await nextTick();
    const name = x.get<HTMLInputElement>("[data-testid='formula-name-input']");
    expect(document.activeElement).toBe(name.element);
    expect(name.element.value).toBe("B3");
    await name.setValue("zz");
    await name.trigger("keydown", { key: "Enter" });
    expect(x.get("[data-testid='formula-name-input']").classes()).toEqual(expect.arrayContaining(["cell-coord-input", "bad", "ao:border-warning"]));
    await name.setValue("$b$12");
    await name.trigger("keydown", { key: "Enter" });
    expect(x.emitted("goto")).toEqual([[11, 1]]);
    expect(x.find("[data-testid='formula-name-input']").exists()).toBe(false);
    await x.get("[data-testid='formula-name-box']").trigger("click");
    await nextTick();
    await x.get("[data-testid='formula-name-input']").trigger("keydown", { key: "Escape" });
    expect(x.emitted("cancel")).toHaveLength(1);
    expect(x.find("[data-testid='formula-name-input']").exists()).toBe(false);
  });

  it("with names: shows the name of the selection, lists the names and takes a typed one", async () => {
    const went: string[] = [];
    const names = { shown: { value: "Sales" }, names: { value: ["Rate", "Sales", "Sales_2"] }, go: (text: string) => text !== "a b" && !!went.push(text) };
    const x = bar({ navigable: true, names });
    const open = () => x.get("[data-testid='formula-name-box']").trigger("click");
    const input = () => x.get<HTMLInputElement>("[data-testid='formula-name-input']");
    const list = () => x.findAll("[data-testid='formula-name-option']").map((o) => o.text());
    expect(x.get("[data-testid='formula-name-box']").text()).toBe("Sales");
    await open();
    expect(list()).toEqual(["Rate", "Sales", "Sales_2"]);
    await input().setValue("sal");
    expect(list()).toEqual(["Sales", "Sales_2"]);
    await input().trigger("keydown", { key: "ArrowUp" });
    await input().trigger("keydown", { key: "Enter" });
    await open();
    await input().setValue("a b");
    await input().trigger("keydown", { key: "Enter" });
    expect(input().classes()).toContain("bad");
    await input().setValue("B2:C4");
    await input().trigger("keydown", { key: "Enter" });
    await open();
    await x.findAll("[data-testid='formula-name-option']")[0].trigger("click");
    await open();
    await input().setValue("b2");
    await input().trigger("keydown", { key: "Enter" });
    expect(went).toEqual(["Sales_2", "B2:C4", "Rate"]);
    expect(x.emitted("named")).toHaveLength(3);
    expect(x.emitted("goto")).toEqual([[1, 1]]);
  });

  it("speaks Vietnamese", () => {
    const Host = defineComponent({
      setup() {
        provideOfficeI18n("vi");
        return () => h(FormulaBar, { coordinate: "A1", value: "", navigable: true });
      },
    });
    w = mount(Host, { attachTo: document.body });
    expect(box(w).attributes("placeholder")).toBe("Chọn một ô để xem công thức hoặc giá trị");
    expect(w.get("[data-testid='formula-name-box']").attributes("title")).toBe("Gõ địa chỉ ô, ví dụ B12, rồi nhấn Enter để đến đó");
    expect(w.get("[data-testid='formula-expand']").attributes("title")).toBe("Mở rộng thanh công thức");
  });
});

describe("parseCellAddress", () => {
  it("reads A1 and $A$1 within a sheet's bounds", () => {
    expect(parseCellAddress("b12")).toEqual([2, 12]);
    expect(parseCellAddress(" $AA$3 ")).toEqual([27, 3]);
    expect(parseCellAddress("XFD1048576")).toEqual([16384, 1048576]);
    for (const bad of ["zz", "A0", "XFE1", "A1048577", "A1:B2", "", "1A"]) expect(parseCellAddress(bad), bad).toBeNull();
  });
});
