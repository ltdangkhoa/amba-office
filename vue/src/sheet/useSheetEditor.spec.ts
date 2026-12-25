// While typed cells wait for a reload, nothing may move them: `saving` is true for the other edits
// of the grid, and typing goes on.
import { createStructureEdit } from "amba-office-render";
import { describe, expect, it, vi } from "vitest";
import { effectScope, ref } from "vue";
import type { SheetEditTransport } from "./sheetEditPorts";
import { useSheetEditor } from "./useSheetEditor";

const flush = () => new Promise((r) => setTimeout(r, 0));

describe("useSheetEditor", () => {
  it("refuses a row insert while a commit waits for the reload, and still opens a cell", async () => {
    const version = ref("v1");
    const active = ref({ row: 0, col: 0 });
    // The file changed outside: the write conflicts, the commit behind it waits for the reload.
    const writeCells = vi.fn(async () => {
      await flush();
      throw { kind: "conflict", message: "changed" };
    });
    const changeStructure = vi.fn(async () => ({ fileVersion: "v3", revisionId: "r3" }));
    const scope = effectScope();
    const editor = scope.run(() =>
      useSheetEditor({
        edit: { writeCells, revertOwnerEdit: vi.fn() } as unknown as SheetEditTransport,
        file: { key: () => "f", has: () => true, editableFormat: () => true, binaryExt: () => null },
        sheetName: () => "S",
        fileVersion: () => version.value,
        active: () => active.value,
        cellAt: () => null,
        move: (dr, dc) => (active.value = { row: active.value.row + dr, col: active.value.col + dc }),
        reload: () => {},
        focusGrid: () => {},
        notify: () => {},
      }),
    )!;
    const structure = createStructureEdit({
      transport: { changeStructure, revertOwnerEdit: vi.fn() } as unknown as Parameters<typeof createStructureEdit>[0]["transport"],
      writer: editor,
      geometry: () => ({ lastRow: 9, lastCol: 9 }),
      sheetName: () => "S",
      selection: () => ({ firstRow: 0, lastRow: 0, firstCol: 0, lastCol: 9 }),
      editable: () => editor.editable.value,
      readOnly: () => editor.readOnly.value,
      editing: () => !!editor.editing.value,
      saving: () => editor.saving.value,
      notify: () => {},
    });
    const insertRow = () => structure.run({ axis: "rows", action: "insert", at: 0, count: 1 });

    editor.open("a");
    void editor.commit("down");
    editor.open("b");
    const second = editor.commit("down");
    await flush();
    await flush();
    expect(editor.saving.value).toBe(true);
    expect(await insertRow()).toBe(false);
    expect(changeStructure).not.toHaveBeenCalled();
    expect(editor.open("c")).toBe(true);
    editor.cancel();

    version.value = "v2";
    await second;
    await flush();
    expect(writeCells).toHaveBeenCalledTimes(1);
    expect(editor.editing.value).toBeNull();
    expect(editor.kept.value.map((k) => k.value)).toEqual(["a", "b"]);
    expect(editor.saving.value).toBe(false);
    expect(await insertRow()).toBe(true);
    scope.stop();
  });
});
