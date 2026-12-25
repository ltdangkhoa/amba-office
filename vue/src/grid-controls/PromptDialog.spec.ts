// The text question: what it starts with, how it is answered, and that it waits for its turn.
import { afterEach, describe, expect, it } from "vitest";
import { flushPromises } from "@vue/test-utils";
import { askConfirm, askPrompt, type PromptAnswer, type PromptQuestion } from "./confirm";

const box = () => document.querySelector<HTMLElement>('[data-testid="confirm-dialog"]');
const at = <T extends HTMLElement>(id: string) => document.querySelector<T>(`[data-testid="confirm-dialog-${id}"]`);
const input = () => at<HTMLInputElement>("input")!;
const q: PromptQuestion = { title: "Create table", message: "Type a range", inputLabel: "Table range", defaultValue: "A1:C5", check: { label: "My table has headers", checked: true }, confirmLabel: "Create", cancelLabel: "Cancel" };

async function start(question: PromptQuestion) {
  const got: Array<PromptAnswer | null> = [];
  void askPrompt(question).then((a) => got.push(a));
  await flushPromises();
  return got;
}
const press = async (key: string, o: KeyboardEventInit = {}) => {
  document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...o }));
  await flushPromises();
};

afterEach(async () => {
  while (box()) {
    at("cancel")!.click();
    await flushPromises();
  }
});

describe("PromptDialog", () => {
  it("starts in the box with its text selected, and gives the text and the check box", async () => {
    const got = await start(q);
    expect(box()!.textContent).toContain("Type a range");
    expect(document.activeElement).toBe(input());
    expect(input().getAttribute("aria-label")).toBe("Table range");
    expect([input().selectionStart, input().selectionEnd]).toEqual([0, 5]);
    input().value = "B2:C3";
    input().dispatchEvent(new Event("input"));
    at<HTMLInputElement>("check")!.click();
    at("confirm")!.click();
    await flushPromises();
    expect(got).toEqual([{ value: "B2:C3", checked: false }]);
    expect(box()).toBeNull();
  });

  it("Enter is OK, but not the Enter that ends an input method's word; Esc is Cancel", async () => {
    const got = await start({ ...q, check: undefined, message: undefined });
    expect(at("check")).toBeNull();
    await press("Enter", { isComposing: true });
    expect(got).toEqual([]);
    await press("Enter");
    expect(got).toEqual([{ value: "A1:C5", checked: false }]);
    const second = await start(q);
    await press("Escape");
    expect(second).toEqual([null]);
  });

  it("waits for the question before it; a destructive one starts on Cancel", async () => {
    const first = askConfirm({ kind: "confirm", title: "Delete?", message: "", confirmLabel: "Delete", cancelLabel: "Cancel", destructive: true });
    const got = await start(q);
    expect(box()!.dataset.kind).toBe("confirm");
    expect(document.activeElement).toBe(at("cancel"));
    at("confirm")!.click();
    expect(await first).toBe("confirm");
    await flushPromises();
    expect(box()!.dataset.kind).toBe("prompt");
    expect(got).toEqual([]);
  });
});
