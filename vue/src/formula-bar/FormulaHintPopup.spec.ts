// The function hint popup over a fake hint-list port: nothing without an anchor, the name list
// (active item, hover moves it, a click accepts, the mouse never takes the focus), the argument
// hint with the current argument, placement and width, vi strings, and the class hooks.
import { afterEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h, nextTick, ref } from "vue";
import { mount, type VueWrapper } from "@vue/test-utils";
import { provideOfficeI18n } from "../i18n";
import FormulaHintPopup from "./FormulaHintPopup.vue";
import type { FormulaArgHint, FormulaHintAnchor, FormulaHintItem, FormulaHintListPort } from "./formulaBar";

let w: VueWrapper | null = null;
afterEach(() => {
  w?.unmount();
  w = null;
});

function port(over: { open?: boolean; anchor?: FormulaHintAnchor | null; hint?: FormulaArgHint | null } = {}) {
  const p = {
    open: ref(over.open ?? true),
    items: ref<FormulaHintItem[]>([
      { name: "SUM", text: "Adds its arguments" },
      { name: "SUMIF", text: "Adds the cells that meet a condition" },
    ]),
    index: ref(0),
    hint: ref<FormulaArgHint | null>(over.hint ?? null),
    anchor: ref<FormulaHintAnchor | null>(over.anchor === undefined ? { left: 30, top: 60, width: 120 } : over.anchor),
    accept: vi.fn(),
  };
  const typed: FormulaHintListPort = p;
  return { p, typed };
}

describe("FormulaHintPopup", () => {
  it("draws nothing without an anchor, or with neither a list nor a hint", async () => {
    const { p, typed } = port({ anchor: null });
    w = mount(FormulaHintPopup, { props: { hints: typed }, attachTo: document.body });
    expect(w.find(".fx-pop").exists()).toBe(false);
    p.anchor.value = { left: 0, top: 0, width: 0 };
    p.open.value = false;
    await nextTick();
    expect(w.find(".fx-pop").exists()).toBe(false);
    p.open.value = true;
    await nextTick();
    expect(w.find(".fx-pop").exists()).toBe(true);
  });

  it("lists the functions: the active one marked, a move highlights, a click accepts, the mouse keeps the focus", async () => {
    const { p, typed } = port();
    w = mount(FormulaHintPopup, { props: { hints: typed }, attachTo: document.body });
    const pop = w.get(".fx-pop");
    expect(pop.attributes("style")).toContain("left: 30px");
    expect(pop.attributes("style")).toContain("top: 60px");
    expect(pop.attributes("style")).toContain("max-width: 240px");
    const list = w.get("[data-testid='formula-fn-list']");
    expect(list.attributes("role")).toBe("listbox");
    expect(list.attributes("aria-label")).toBe("Matching functions");
    const items = () => w!.findAll("[data-testid='formula-fn-item']");
    expect(items().map((i) => i.attributes("data-name"))).toEqual(["SUM", "SUMIF"]);
    expect(items()[0].classes()).toEqual(expect.arrayContaining(["fx-item", "active"]));
    expect(items()[0].attributes("data-active")).toBe("1");
    expect(items()[0].attributes("aria-selected")).toBe("true");
    expect(items()[1].get(".fx-name").text()).toBe("SUMIF");
    expect(items()[1].get(".fx-desc").text()).toBe("Adds the cells that meet a condition");
    await items()[1].trigger("mousemove");
    expect(p.index.value).toBe(1);
    expect(items()[1].classes()).toContain("active");
    expect(items()[0].classes()).not.toContain("active");
    await items()[1].trigger("click");
    expect(p.accept).toHaveBeenCalledWith(1);
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    items()[0].element.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
    p.anchor.value = { left: 0, top: 0, width: 400 };
    await nextTick();
    expect(w.get(".fx-pop").attributes("style")).toContain("max-width: 400px");
  });

  it("shows the argument hint with the current argument in bold while the list is closed", () => {
    const hint = { parts: [{ text: "SUM(", current: false }, { text: "number1", current: true }, { text: ", …)", current: false }], text: "Adds its arguments" };
    const { typed } = port({ open: false, hint });
    w = mount(FormulaHintPopup, { props: { hints: typed }, attachTo: document.body });
    expect(w.find("[data-testid='formula-fn-list']").exists()).toBe(false);
    const box = w.get("[data-testid='formula-arg-hint']");
    expect(box.classes()).toContain("fx-hint");
    expect(box.get(".fx-sig").text()).toBe("SUM(number1, …)");
    expect(box.get("[data-testid='formula-arg-current']").text()).toBe("number1");
    expect(box.get(".fx-cur").element.tagName).toBe("B");
    expect(box.get(".fx-desc").text()).toBe("Adds its arguments");
  });

  it("speaks Vietnamese", () => {
    const { typed } = port();
    const Host = defineComponent({
      setup() {
        provideOfficeI18n("vi");
        return () => h(FormulaHintPopup, { hints: typed });
      },
    });
    w = mount(Host, { attachTo: document.body });
    expect(w.get("[data-testid='formula-fn-list']").attributes("aria-label")).toBe("Các hàm phù hợp");
  });
});
