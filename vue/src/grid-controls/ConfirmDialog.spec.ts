// The dialog's answers: which buttons a question has, what Esc means, where the focus starts, and
// that questions wait for each other.
import { afterEach, describe, expect, it } from "vitest";
import { flushPromises } from "@vue/test-utils";
import { askConfirm, type ConfirmQuestion } from "./confirm";

const box = () => document.querySelector<HTMLElement>('[data-testid="confirm-dialog"]');
const button = (id: string) => document.querySelector<HTMLButtonElement>(`[data-testid="confirm-dialog-${id}"]`);
const three: ConfirmQuestion = { kind: "confirm", title: "Data validation", message: "Pick a colour\nContinue?", confirmLabel: "Yes", noLabel: "No", cancelLabel: "Cancel" };

/** Starts a question without waiting for its answer. */
async function start(q: ConfirmQuestion) {
  const got: string[] = [];
  void askConfirm(q).then((a) => got.push(a));
  await flushPromises();
  return got;
}
const esc = () => document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));

afterEach(async () => {
  while (box()) {
    button("confirm")!.click();
    await flushPromises();
  }
});

describe("ConfirmDialog", () => {
  it("has three answers, starts on the first and is gone after one", async () => {
    for (const id of ["confirm", "no", "cancel"]) {
      const got = await start(three);
      expect(box()!.dataset.kind).toBe("confirm");
      expect([...box()!.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Cancel", "No", "Yes"]);
      expect(box()!.textContent).toContain("Pick a colour\nContinue?");
      expect(document.activeElement).toBe(button("confirm"));
      button(id)!.click();
      await flushPromises();
      expect(got).toEqual([id]);
      expect(box()).toBeNull();
    }
  });

  it("starts on the answer the question names, else on Cancel when it is destructive, else on the first", async () => {
    const cases: [Partial<ConfirmQuestion>, string][] = [
      [{}, "confirm"],
      [{ destructive: true }, "cancel"],
      [{ start: "no" }, "no"],
      [{ start: "cancel" }, "cancel"],
      [{ start: "confirm", destructive: true }, "confirm"],
      // A button that is not there.
      [{ start: "no", noLabel: undefined }, "confirm"],
      [{ start: "no", noLabel: undefined, destructive: true }, "cancel"],
      [{ kind: "alert", start: "no" }, "confirm"],
    ];
    for (const [more, id] of cases) {
      await start({ ...three, ...more });
      expect(document.activeElement, JSON.stringify(more)).toBe(button(id));
      button("confirm")!.click();
      await flushPromises();
    }
  });

  it("Enter pressed anew answers, a held one does not", async () => {
    await start(three);
    const enter = (repeat: boolean) => {
      const e = new KeyboardEvent("keydown", { key: "Enter", repeat, bubbles: true, cancelable: true });
      document.activeElement!.dispatchEvent(e);
      return e.defaultPrevented;
    };
    // The browser clicks the focused button unless the key was taken.
    expect([enter(true), enter(false)]).toEqual([true, false]);
  });

  it("Esc is Cancel, and OK where that is the only answer", async () => {
    const got = await start(three);
    esc();
    await flushPromises();
    expect(got).toEqual(["cancel"]);
    const alert = await start({ kind: "alert", title: "T", message: "M", confirmLabel: "OK" });
    expect([...box()!.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["OK"]);
    esc();
    await flushPromises();
    expect(alert).toEqual(["confirm"]);
  });

  it("two answers without a No", async () => {
    await start({ ...three, noLabel: undefined });
    expect(button("no")).toBeNull();
    expect(button("cancel")).not.toBeNull();
  });

  it("a second question waits for the first answer", async () => {
    const a = await start(three);
    const b = await start({ ...three, title: "Second" });
    expect(document.querySelectorAll('[data-testid="confirm-dialog"]')).toHaveLength(1);
    expect(box()!.textContent).toContain("Data validation");
    button("no")!.click();
    await flushPromises();
    expect([a, b]).toEqual([["no"], []]);
    expect(box()!.textContent).toContain("Second");
    button("cancel")!.click();
    await flushPromises();
    expect(b).toEqual(["cancel"]);
  });
});
