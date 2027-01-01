// @vitest-environment jsdom
// The dialog of data validation: what it shows of a rule and what its buttons write.
import { newDataRule, type DataRule } from "amba-office-render";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createApp, nextTick, ref, shallowRef, type App } from "vue";
import type { DataValidationPort, DataValidationStart } from "./dataValidation";
import DataValidationDialog from "./DataValidationDialog.vue";

let app: App | undefined;
afterEach(() => {
  app?.unmount();
  document.body.innerHTML = "";
});

async function open(start: DataValidationStart | null) {
  const validation = { open: ref(true), start: shallowRef(start), failed: ref(false), save: vi.fn<DataValidationPort["save"]>(async () => {}), close: vi.fn() };
  app = createApp(DataValidationDialog, { validation });
  app.mount(document.body.appendChild(document.createElement("div")));
  await nextTick();
  return validation;
}
const one = <T extends HTMLElement = HTMLInputElement>(id: string) => document.querySelector<T>(`[data-testid="canvas-dv-${id}"]`)!;
const set = async (id: string, value: string) => {
  const e = one<HTMLInputElement | HTMLSelectElement>(id);
  e.value = value;
  e.dispatchEvent(new Event(e instanceof HTMLSelectElement ? "change" : "input"));
  await nextTick();
};
const press = async (id: string) => (one(id).click(), nextTick());
const whole: DataRule = { ...newDataRule(), kind: "whole", formula1: "1", formula2: "9", error: "1 to 9" };

describe("the dialog of data validation", () => {
  it("makes a rule once it is whole", async () => {
    const v = await open({ found: null, range: "B2:B5" });
    expect(one<HTMLButtonElement>("ok").disabled).toBe(true);
    expect(one("clear")).toBeNull();
    await set("kind", "decimal");
    await set("a", "1,5");
    expect(one<HTMLButtonElement>("ok").disabled).toBe(true);
    await set("operator", "greaterThan");
    expect(one("b")).toBeNull();
    await press("blank");
    await press("ok");
    expect(v.save).toHaveBeenCalledWith("B2:B5", { ...newDataRule(), kind: "decimal", operator: "greaterThan", formula1: "1,5", allowBlank: false });
  });

  it("shows the rule that is there, clears it, and takes all its cells", async () => {
    const v = await open({ found: { range: "B2:B9", rule: whole }, range: "B2" });
    expect([one("a").value, one("b").value, one("error").value]).toEqual(["1", "9", "1 to 9"]);
    expect(one<HTMLDetailsElement>("alert").open).toBe(true);
    await press("all");
    expect(one("range").value).toBe("B2:B9");
    await press("clear");
    expect(v.save).toHaveBeenLastCalledWith("B2:B9", null);
  });

  it("drops the values of another kind, and a rule that says nothing is none", async () => {
    const v = await open({ found: { range: "B2", rule: whole }, range: "B2" });
    await set("kind", "list");
    expect(one("a").value).toBe("");
    expect(one("all")).toBeNull();
    await set("kind", "any");
    await press("ok");
    expect(v.save).toHaveBeenLastCalledWith("B2", null);
    await set("prompt", "Type here");
    await press("ok");
    expect(v.save).toHaveBeenLastCalledWith("B2", expect.objectContaining({ kind: "any", prompt: "Type here" }));
  });

  it("waits for the rule to be read, and leaves with Esc", async () => {
    const v = await open(null);
    expect(one("kind")).toBeNull();
    expect(one<HTMLButtonElement>("ok").disabled).toBe(true);
    one("dialog").dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(v.close).toHaveBeenCalled();
    expect(v.save).not.toHaveBeenCalled();
  });
});
