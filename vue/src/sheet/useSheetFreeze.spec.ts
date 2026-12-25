// Freeze panes over a host in memory: the menu, the write with its undo step, the view-only freeze
// of a file that cannot be written, and a host without the call.
import { describe, expect, it, vi } from "vitest";
import { ref } from "vue";
import type { FrozenSplit } from "amba-office-render";
import { sheetText, useSheetFreeze, useSheetFrozenView, type SheetFreezeOptions } from ".";

function make(over: Partial<SheetFreezeOptions["edit"]> = {}, fileFrozen: FrozenSplit | null = null) {
  const sheet = ref("Data");
  const active = ref({ row: 2, col: 1 });
  const readOnly = ref(false);
  const freezeCall = vi.fn(async () => ({ fileVersion: "v2", revisionId: "r1" }) as never);
  const revert = vi.fn(async () => ({ fileVersion: "v3", revisionId: "u1" }));
  const steps: Array<{ replay?: (side: "before" | "after") => Promise<boolean> }> = [];
  const said: Array<[string, boolean | undefined]> = [];
  const view = useSheetFrozenView(() => sheet.value);
  const freeze = useSheetFreeze({
    view,
    editor: { editable: ref(true), readOnly, editing: ref(null), saving: ref(false), send: (call) => call("v1"), record: (s) => void steps.push(s as never) },
    edit: { freeze: freezeCall, revertOwnerEdit: revert, ...over },
    sheetName: () => sheet.value,
    active: () => active.value,
    fileFrozen: () => fileFrozen,
    text: sheetText,
    notify: (k, _p, warn) => void said.push([k, warn]),
  });
  return { freeze, view, sheet, active, readOnly, freezeCall, revert, steps, said };
}

describe("useSheetFreeze", () => {
  it("offers the three freezes, and unfreeze while one is shown", () => {
    const { freeze, active } = make();
    expect(freeze.menuItems().map((i) => [i.id, i.label, i.icon, i.disabled])).toEqual([
      ["freeze-at", "Freeze panes at this cell", "mdi:snowflake", false],
      ["freeze-row", "Freeze top row", "mdi:table-row", undefined],
      ["freeze-col", "Freeze first column", "mdi:table-column", undefined],
    ]);
    active.value = { row: 0, col: 0 };
    expect(freeze.menuItems()[0].disabled).toBe(true);
    expect(make({}, { rows: 1, cols: 0 }).freeze.menuItems().map((i) => i.id)).toEqual(["freeze-at", "freeze-row", "freeze-col", "unfreeze"]);
  });

  it("writes the freeze at the active cell as one undo step", async () => {
    const { freeze, freezeCall, revert, steps, view } = make();
    freeze.menuItems()[0].run();
    await vi.waitFor(() => expect(steps).toHaveLength(1));
    expect(freezeCall.mock.calls).toEqual([["Data", 2, 1, "v1"]]);
    await steps[0].replay!("before");
    expect(revert).toHaveBeenCalledWith("r1", "v1");
    expect(view.frozenView()).toBeUndefined();
  });

  it("freezes only the view of a file that cannot be written, until the file is", async () => {
    const { freeze, freezeCall, view, sheet, readOnly, said } = make();
    readOnly.value = true;
    await freeze.freezeFirstRow();
    expect(freezeCall).not.toHaveBeenCalled();
    expect(said).toEqual([["canvas_freeze_view_only", true]]);
    expect(view.frozenView()).toEqual({ rows: 1, cols: 0 });
    sheet.value = "Other";
    expect(view.frozenView()).toBeUndefined();
    sheet.value = "Data";
    readOnly.value = false;
    await freeze.freezeFirstCol();
    expect(view.frozenView()).toBeUndefined();
  });

  it("has no menu items on a host without the call", () => {
    expect(make({ freeze: undefined }).freeze.menuItems()).toEqual([]);
  });
});
