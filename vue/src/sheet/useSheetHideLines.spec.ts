// @vitest-environment jsdom
// The entries that hide and show rows and columns over a host in memory, and a host without the call.
import { describe, expect, it, vi } from "vitest";
import { ref, shallowRef } from "vue";
import { Axis, SHEET_COLS, SheetGeometry } from "amba-office-render";
import { sheetText, useSheetHideLines, type SheetHideLinesOptions } from ".";

function make(over: Partial<SheetHideLinesOptions["edit"]> = {}) {
  const readOnly = ref(false);
  const call = vi.fn(async () => ({ fileVersion: "v2", revisionId: "r1", recalculated: 0 }));
  const revert = vi.fn(async () => ({ fileVersion: "v3", revisionId: "u1" }));
  const steps: Array<{ replay?: (side: "before" | "after") => Promise<boolean> }> = [];
  const said: unknown[] = [];
  const geometry = new SheetGeometry({ rows: new Axis(100, 20, [{ first: 2, last: 2, size: 0 }]), cols: new Axis(26, 64), lastRow: 9, lastCol: 3 });
  const hide = useSheetHideLines({
    editor: { editable: ref(true), readOnly, editing: ref(null), saving: ref(false), send: (write) => write("v1"), record: (s) => void steps.push(s as never) },
    edit: { hideLines: call, revertOwnerEdit: revert, ...over },
    geometry: shallowRef(geometry),
    sheetName: () => "Data",
    selection: () => ({ firstRow: 1, lastRow: 3, firstCol: 0, lastCol: SHEET_COLS - 1 }),
    text: sheetText,
    notify: (k, _p, warn) => void said.push([k, warn]),
  });
  return { hide, readOnly, call, revert, steps, said };
}

describe("useSheetHideLines", () => {
  it("names what it hides, and writes it as one undo step", async () => {
    const { hide, call, revert, steps } = make();
    const items = hide.menuItems();
    expect(items.map((i) => [i.id, i.label, i.shortcut, i.disabled])).toEqual([
      ["hide-lines", "Hide 3 rows", expect.stringMatching(/^(⌃|Ctrl\+)9$/), false],
      ["show-rows", "Unhide rows", expect.stringMatching(/^(⌃⇧|Ctrl\+Shift\+)9$/), false],
    ]);
    items[0].run();
    await vi.waitFor(() => expect(steps).toHaveLength(1));
    expect(call.mock.calls).toEqual([["Data", "rows", 1, 3, true, "v1"]]);
    await steps[0].replay!("before");
    expect(revert).toHaveBeenCalledWith("r1", "v1");
  });

  it("is greyed out while the file is busy, and not there without the host's call", () => {
    const { hide, readOnly } = make();
    readOnly.value = true;
    expect(hide.menuItems().map((i) => i.disabled)).toEqual([true, true]);
    const none = make({ hideLines: undefined }).hide;
    expect(none.menuItems()).toEqual([]);
    expect(none.handleKey(new KeyboardEvent("keydown", { key: "9", code: "Digit9", ctrlKey: true }))).toBe(false);
  });
});
