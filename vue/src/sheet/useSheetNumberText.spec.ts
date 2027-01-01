// @vitest-environment jsdom
// The entries for numbers stored as text over a host in memory, and hosts and files without them.
import { describe, expect, it, vi } from "vitest";
import { ref } from "vue";
import { CELL_NUMBER_TEXT } from "amba-office-render";
import { sheetText, useSheetNumberText, type SheetNumberTextOptions } from ".";

const A1_A3 = { firstRow: 0, lastRow: 2, firstCol: 0, lastCol: 0 };

function make(over: Partial<SheetNumberTextOptions> = {}) {
  const readOnly = ref(false);
  const call = vi.fn(async () => ({ fileVersion: "v2", revisionId: "r1", recalculated: 0 }));
  const steps: unknown[] = [];
  const numbers = useSheetNumberText({
    editor: { editable: ref(true), readOnly, editing: ref(null), saving: ref(false), send: (write) => write("v1"), record: (s) => void steps.push(s) },
    edit: { numberText: call, revertOwnerEdit: vi.fn() },
    sheetName: () => "Data",
    ranges: () => [A1_A3],
    cellAt: (row) => ({ cell: { value: { kind: "text", value: "7" }, flags: row === 1 ? CELL_NUMBER_TEXT : 0 } }),
    text: sheetText,
    notify: () => {},
    ...over,
  });
  return { numbers, readOnly, call, steps };
}

describe("useSheetNumberText", () => {
  it("offers both, and writes the whole selection as one undo step", async () => {
    const { numbers, call, steps, readOnly } = make();
    const items = numbers.menuItems();
    expect(items.map((i) => [i.id, i.label, i.disabled])).toEqual([
      ["number-convert", "Convert to number", false],
      ["number-ignore", "Ignore number stored as text", false],
    ]);
    items[0].run();
    await vi.waitFor(() => expect(steps).toHaveLength(1));
    expect(call.mock.calls).toEqual([["Data", [A1_A3], "convert", "v1"]]);
    readOnly.value = true;
    expect(numbers.menuItems().map((i) => i.disabled)).toEqual([true, true]);
  });

  it("does not offer to ignore in a file that cannot hold it, and nothing without the host's call", () => {
    expect(make({ canIgnore: () => false }).numbers.menuItems().map((i) => i.id)).toEqual(["number-convert"]);
    expect(make({ edit: { revertOwnerEdit: vi.fn() } }).numbers.menuItems()).toEqual([]);
  });
});
