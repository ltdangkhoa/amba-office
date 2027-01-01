// @vitest-environment jsdom
// The list of conditional formats and the form of one: what each button writes.
import { condKindOf, newCondDraft, type CondKind, type CondRule } from "amba-office-render";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createApp, nextTick, ref, shallowRef, type App } from "vue";
import CondFormatDialog from "./CondFormatDialog.vue";
import type { CondFormatPort } from "./condFormat";

let app: App | undefined;
afterEach(() => {
  app?.unmount();
  document.body.innerHTML = "";
});

const look = { fill: "FFC7CE", fontColor: null, bold: false, italic: false, underline: false, strike: false };
const ruleOf = (rule: number, kind: CondKind, over: Partial<CondRule> = {}): CondRule => ({ at: { block: 0, rule }, range: "A1:A9", kind, style: look, stopIfTrue: false, shown: true, ...over });
const value: CondKind = { type: "cellIs", operator: "greaterThan", formulas: ["1,5"] };

function open(view: "rules" | "form", rules: CondRule[], form: CondFormatPort["form"]["value"] = null) {
  const cond = {
    view: ref(view), rules: shallowRef(rules), failed: ref(false), form: shallowRef(form),
    edit: vi.fn(), change: vi.fn(async () => true), save: vi.fn(async () => {}), back: vi.fn(), close: vi.fn(),
  };
  const host = document.body.appendChild(document.createElement("div"));
  app = createApp(CondFormatDialog, { cond });
  app.mount(host);
  return cond;
}
const all = (id: string) => [...document.querySelectorAll<HTMLElement>(`[data-testid="canvas-cf-${id}"]`)];
const press = async (id: string, i = 0) => {
  all(id)[i].click();
  await nextTick();
};
const type = async (id: string, text: string) => {
  const e = all(id)[0] as HTMLInputElement | HTMLSelectElement;
  e.value = text;
  e.dispatchEvent(new Event(e instanceof HTMLSelectElement ? "change" : "input"));
  await nextTick();
};

describe("the rules of a sheet", () => {
  it("are said in words, moved, deleted and cleared", async () => {
    const cond = open("rules", [ruleOf(0, value), ruleOf(1, { type: "other", rule_type: "x" }, { shown: false })]);
    expect(all("rule").map((e) => e.textContent)).toEqual([expect.stringContaining("greater than 1,5"), expect.stringContaining("not drawn here")]);
    expect((all("edit")[1] as HTMLButtonElement).disabled).toBe(true);
    await press("down");
    expect(cond.change).toHaveBeenLastCalledWith({ change: "order", order: [{ block: 0, rule: 1 }, { block: 0, rule: 0 }] });
    await nextTick();
    await press("delete", 1);
    expect(cond.change).toHaveBeenLastCalledWith({ change: "delete", at: { block: 0, rule: 1 } });
    await nextTick();
    await press("clear");
    expect(cond.change).toHaveBeenLastCalledWith({ change: "clear" });
  });
});

describe("the form of a rule", () => {
  it("adds a rule once it is whole", async () => {
    const cond = open("form", [], { rule: null, type: "value", range: "B2:B5" });
    expect((all("ok")[0] as HTMLButtonElement).disabled).toBe(true);
    await type("a", "10");
    await press("look-2");
    await press("bold");
    await press("ok");
    expect(cond.save).toHaveBeenCalledWith({
      change: "add", range: "B2:B5", stopIfTrue: false,
      rule: { type: "cellIs", operator: "greaterThan", formulas: ["10"] },
      style: { fill: "C6EFCE", fontColor: "006100", bold: true, italic: false, underline: false, strike: false },
    });
  });

  it("says only what differs of a rule that is there", async () => {
    const cond = open("form", [], { rule: ruleOf(3, value), type: "value", range: "A1:A9" });
    await type("range", "A1:A20");
    await press("ok");
    expect(cond.save).toHaveBeenCalledWith({ change: "set", at: { block: 0, rule: 3 }, range: "A1:A20" });
    expect(cond.back).not.toHaveBeenCalled();
  });

  it("writes nothing when nothing differs", async () => {
    const cond = open("form", [], { rule: ruleOf(3, value), type: "value", range: "A1:A9" });
    await press("ok");
    expect(cond.save).not.toHaveBeenCalled();
    expect(cond.back).toHaveBeenCalled();
  });

  it("gives a colour scale no look", async () => {
    const cond = open("form", [], { rule: null, type: "scale", range: "A1:A9" });
    expect(all("look-0")).toHaveLength(0);
    await press("size-2");
    all("size-2")[0].dispatchEvent(new Event("change"));
    await nextTick();
    expect(all("point")).toHaveLength(2);
    await press("ok");
    const [change] = cond.save.mock.calls[0] as unknown as [{ rule: CondKind; style?: unknown }];
    expect(change.style).toBeUndefined();
    expect(change.rule.type).toBe("colorScale");
  });

  it("leaves with Esc and writes nothing", () => {
    const cond = open("form", [], { rule: null, type: "value", range: "A1" });
    all("dialog")[0].dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(cond.back).toHaveBeenCalled();
  });
});

it("has a form for each kind that it offers", () => {
  expect(condKindOf(newCondDraft("icons"))).toMatchObject({ type: "iconSet" });
});
