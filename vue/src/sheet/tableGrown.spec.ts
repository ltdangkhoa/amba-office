// A table that takes the column beside it for a typed value says so, and gives it back on a press:
// the text stays. It stands while the person types on.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises } from "@vue/test-utils";
import { effectScope, shallowRef } from "vue";
import { useSheetEditor, type SheetEditTransport } from ".";

const TABLE = { name: "T", range: { firstRow: 0, firstCol: 0, lastRow: 9, lastCol: 10 }, headerRows: 1, totalsRows: 0 };
const WIDER = { ...TABLE, range: { ...TABLE.range, lastCol: 11 } };

function setup(over: Record<string, unknown> = {}) {
  const sent: string[] = [];
  const calls: unknown[][] = [];
  const sheet = shallowRef("Data");
  const tables = shallowRef([TABLE]);
  const header = { text: "" };
  let n = 0;
  const write = (name: string) => async (...a: unknown[]) => {
    calls.push([name, ...a]);
    sent.push(name === "revertOwnerEdit" ? `${name} ${a[0]}` : name);
    return { fileVersion: `own${++n}`, revisionId: `r${n}`, cells: [], recalculated: 0 };
  };
  const edit = { ...Object.fromEntries(["writeCells", "expandTable", "expandTableRange", "resizeTable", "revertOwnerEdit"].map((k) => [k, write(k)])), ...over } as unknown as SheetEditTransport;
  const scope = effectScope();
  const editor = scope.run(() =>
    useSheetEditor({
      edit,
      file: { has: () => true, key: () => "one.xlsx", editableFormat: () => true, binaryExt: () => null },
      sheetName: () => sheet.value,
      fileVersion: () => "v0",
      active: () => ({ row: 7, col: 11 }),
      cellAt: (row, col) => (row === 0 && col === 11 && header.text ? ({ cell: { row, col, text: header.text } } as never) : null),
      cellRead: () => true,
      move: () => {},
      reload: () => {},
      focusGrid: () => {},
      notify: () => {},
      tables: () => tables.value,
    }),
  )!;
  const type = async (row: number, col: number, text: string) => {
    await editor.send((base) => edit.writeCells("Data", [{ row, col, value: text }] as never, base));
    editor.record({ sheet: "Data", cells: [{ row, col, before: "", after: text }] } as never);
    await editor.tables.expandAt(row, col)?.();
    await flushPromises();
  };
  return { editor, sent, calls, sheet, tables, header, type, scope };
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

  it("still offers it after more was typed, and then takes only the column out, with its given name", async () => {
    const t = setup();
    await t.type(7, 11, "a note");
    t.tables.value = [WIDER];
    await t.type(8, 11, "another");
    await t.type(2, 20, "elsewhere");
    expect(t.editor.grown.value?.col).toBe(11);
    t.calls.length = 0;
    t.editor.dropGrown();
    await vi.advanceTimersByTimeAsync(1000);
    expect(t.calls.map((c) => c.slice(0, -1))).toEqual([
      ["resizeTable", "Data", "T", TABLE.range],
      ["writeCells", "Data", [{ row: 0, col: 11, value: "" }]],
    ]);
    expect(t.editor.grown.value).toBe(null);
  });

  it("keeps a header the person wrote", async () => {
    const t = setup();
    t.header.text = "Notes";
    await t.type(7, 11, "a note");
    t.tables.value = [WIDER];
    await t.type(8, 11, "another");
    t.calls.length = 0;
    t.editor.dropGrown();
    await vi.advanceTimersByTimeAsync(1000);
    expect(t.calls.map((c) => c[0])).toEqual(["resizeTable"]);
  });

  it("goes with the column, with the sheet, after a while, and when the table was not changed", async () => {
    const t = setup();
    await t.type(7, 11, "a note");
    t.tables.value = [WIDER];
    await t.type(2, 20, "elsewhere");
    t.sheet.value = "Other";
    expect(t.editor.grown.value).toBe(null);
    t.sheet.value = "Data";
    expect(t.editor.grown.value).not.toBe(null);
    t.tables.value = [TABLE];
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
