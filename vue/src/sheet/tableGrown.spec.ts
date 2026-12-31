// A table that takes the column beside it for a typed value says so, and gives it back on a press:
// only the growth is undone, the text stays. Anything done since ends the offer.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises } from "@vue/test-utils";
import { effectScope } from "vue";
import { useSheetEditor, type SheetEditTransport } from ".";

const TABLE = { name: "T", range: { firstRow: 0, firstCol: 0, lastRow: 9, lastCol: 10 }, headerRows: 1, totalsRows: 0 };

function setup(over: Record<string, unknown> = {}) {
  const sent: string[] = [];
  let n = 0;
  const write = (name: string) => async (...a: unknown[]) => {
    sent.push(name === "revertOwnerEdit" ? `${name} ${a[0]}` : name);
    return { fileVersion: `own${++n}`, revisionId: `r${n}`, cells: [], recalculated: 0 };
  };
  const edit = { ...Object.fromEntries(["writeCells", "expandTable", "expandTableRange", "revertOwnerEdit"].map((k) => [k, write(k)])), ...over } as unknown as SheetEditTransport;
  const scope = effectScope();
  const editor = scope.run(() =>
    useSheetEditor({
      edit,
      file: { has: () => true, key: () => "one.xlsx", editableFormat: () => true, binaryExt: () => null },
      sheetName: () => "Data",
      fileVersion: () => "v0",
      active: () => ({ row: 7, col: 11 }),
      cellAt: () => null,
      move: () => {},
      reload: () => {},
      focusGrid: () => {},
      notify: () => {},
      tables: () => [TABLE],
    }),
  )!;
  const type = async (row: number, col: number, text: string) => {
    await editor.send((base) => edit.writeCells("Data", [{ row, col, value: text }] as never, base));
    editor.record({ sheet: "Data", cells: [{ row, col, before: "", after: text }] } as never);
    await editor.tables.expandAt(row, col)?.();
    await flushPromises();
  };
  return { editor, sent, type, scope };
}

describe("a table that grew by itself", () => {
  beforeEach(() => void vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] }));
  afterEach(() => void vi.useRealTimers());

  it("says which column it took, and leaves it out again with the text kept", async () => {
    const t = setup();
    await t.type(7, 11, "a note");
    expect(t.sent).toEqual(["writeCells", "expandTable"]);
    expect(t.editor.grown.value?.col).toBe(11);
    t.editor.dropGrown();
    await vi.advanceTimersByTimeAsync(1000);
    expect(t.sent).toEqual(["writeCells", "expandTable", "revertOwnerEdit r2"]);
    expect(t.editor.grown.value).toBe(null);
    expect(t.editor.undoStack.value.length).toBe(1);
    t.editor.dropGrown();
    await flushPromises();
    expect(t.sent.length).toBe(3);
  });

  it("says so for a pasted block too, and nothing for a row below", async () => {
    const t = setup();
    await t.editor.tables.expandFor({ firstRow: 2, lastRow: 4, firstCol: 11, lastCol: 12 })?.();
    expect(t.editor.grown.value?.col).toBe(11);
    const below = setup();
    await below.type(10, 0, "a row");
    expect(below.sent).toEqual(["writeCells", "expandTable"]);
    expect(below.editor.grown.value).toBe(null);
  });

  it("ends with the next edit, after a while, and when the table was not changed", async () => {
    const t = setup();
    await t.type(7, 11, "a note");
    await t.type(2, 20, "elsewhere");
    expect(t.editor.grown.value).toBe(null);
    const waited = setup();
    await waited.type(7, 11, "a note");
    vi.advanceTimersByTime(12_001);
    expect(waited.editor.grown.value).toBe(null);
    const refused = setup({ expandTable: async () => Promise.reject(new Error("no")) });
    await refused.type(7, 11, "a note");
    expect(refused.editor.grown.value).toBe(null);
  });
});
