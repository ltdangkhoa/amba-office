// F9 in a workbook that is calculated by hand.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";
import type { EditStep } from "amba-office-render";
import { useSheetCalculate } from "./useSheetCalculate";

function setup() {
  const calculate = vi.fn(async (_base: string) => ({ fileVersion: "v2", revisionId: "r1" }));
  const s = { waits: ref(true), shown: ref("v1"), base: ref("v1"), saving: ref(false), commits: ref(0), editable: ref(true), readOnly: ref(false), checking: ref(false), editing: ref<object | null>(null) };
  const steps: EditStep[] = [];
  const commit = vi.fn(async () => {});
  const revertOwnerEdit = vi.fn(async (_id: string, _base: string) => ({ fileVersion: "v3", revisionId: "r2" }));
  const editor = { editable: s.editable, readOnly: s.readOnly, saving: s.saving, commits: s.commits, checking: s.checking, editing: s.editing, commit, record: (step: EditStep) => steps.push(step), baseVersion: () => s.base.value, send: (write: (base: string) => Promise<unknown>) => write(s.base.value) };
  const scope = effectScope();
  const tool = scope.run(() => useSheetCalculate({ edit: { calculate, revertOwnerEdit }, sheetName: () => "Data", editor: editor as never, fileVersion: () => s.shown.value, valuesWait: () => s.waits.value }))!;
  const press = (init: KeyboardEventInit = {}) => tool.handleKey(new KeyboardEvent("keydown", { key: "F9", cancelable: true, ...init }));
  return { ...s, tool, calculate, commit, revertOwnerEdit, steps, press, scope };
}

describe("calculating by hand", () => {
  beforeEach(() => void vi.useRealTimers());

  it("calculates once for F9, and only when values wait", async () => {
    const t = setup();
    expect(t.press()).toBe(true);
    expect(t.press()).toBe(true);
    await nextTick();
    expect(t.calculate.mock.calls).toEqual([["v1"]]);
    t.waits.value = false;
    t.press();
    await nextTick();
    expect(t.calculate).toHaveBeenCalledTimes(1);
    expect(t.press({ ctrlKey: true })).toBe(false);
  });

  it("waits for the text typed before it to be saved and shown", async () => {
    const t = setup();
    t.waits.value = false;
    t.saving.value = true;
    t.press();
    await nextTick();
    t.saving.value = false;
    t.base.value = "v2";
    await nextTick();
    // Saved, but the grid still shows the version before, which knows of nothing that waits.
    expect(t.calculate).not.toHaveBeenCalled();
    t.waits.value = true;
    t.shown.value = "v2";
    await nextTick();
    expect(t.calculate.mock.calls).toEqual([["v2"]]);
  });

  it("waits for the rule of the typed cell to be asked", async () => {
    const t = setup();
    t.checking.value = true;
    t.press();
    await nextTick();
    expect(t.calculate).not.toHaveBeenCalled();
    t.checking.value = false;
    await nextTick();
    expect(t.calculate).toHaveBeenCalledTimes(1);
  });

  it("is an undo step of its own, and takes an open cell with it", async () => {
    const t = setup();
    t.editing.value = {};
    t.tool.calculate();
    expect(t.commit).toHaveBeenCalledTimes(1);
    await vi.waitFor(() => expect(t.steps.length).toBe(1));
    expect(await t.steps[0].replay!("before")).toBe(true);
    expect(t.revertOwnerEdit.mock.calls).toEqual([["r1", "v1"]]);
    expect(await t.steps[0].replay!("after")).toBe(true);
    expect(t.calculate).toHaveBeenCalledTimes(2);
  });

  it("does nothing in a file that cannot be written, and leaves the key", () => {
    const t = setup();
    t.editable.value = false;
    expect(t.press()).toBe(false);
    t.tool.calculate();
    expect(t.calculate).not.toHaveBeenCalled();
    expect(t.tool.waits.value).toBe(true);
  });

  it("forgets the key when it is over", async () => {
    vi.useFakeTimers();
    const t = setup();
    t.saving.value = true;
    t.press();
    await vi.advanceTimersByTimeAsync(11_000);
    t.saving.value = false;
    await nextTick();
    expect(t.calculate).not.toHaveBeenCalled();
    t.scope.stop();
  });
});
