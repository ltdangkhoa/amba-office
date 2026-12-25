import { SheetGeometry, type CellRect, type EditWriter, type StructureTransport } from "amba-office-render";
import { describe, expect, it, vi } from "vitest";
import { ref, shallowRef } from "vue";
import { sheetText, useSheetStructure } from ".";

const layout = { lastRow: 9, lastCol: 9, defaultRowHeight: 15, defaultColWidth: 9, rowsHiddenByDefault: false, rows: [], cols: [], frozen: null, showGridLines: true, merges: [], sheetIndex: 0, fileVersion: "v1" };

function make(selection: CellRect, over: Partial<StructureTransport> = {}) {
  const written = vi.fn(async () => ({ fileVersion: "v2", revisionId: "r1" }));
  const edit = { changeStructure: written, shiftCells: written, revertOwnerEdit: written, ...over } as unknown as StructureTransport;
  const said: string[] = [];
  const steps: unknown[] = [];
  const writer = {
    async send(call: (base: string) => Promise<unknown>, _shown: unknown, refused?: (message: string) => boolean) {
      try {
        return await call("v1");
      } catch (e) {
        if (!refused?.((e as Error).message)) throw e;
        return null;
      }
    },
    record: (step: unknown) => void steps.push(step),
  } as unknown as EditWriter;
  const structure = useSheetStructure({
    editor: {
      editable: ref(true),
      readOnly: ref(false),
      editing: ref(null),
      saving: ref(false),
      send: writer.send,
      record: writer.record,
    },
    edit,
    geometry: shallowRef(new SheetGeometry(layout as never)),
    sheetName: () => "Data",
    selection: () => selection,
    text: sheetText,
    notify: (key, params) => said.push(sheetText(key, params)),
  });
  return { structure, written, said, steps };
}
const cells: CellRect = { firstRow: 1, firstCol: 1, lastRow: 2, lastCol: 2 };
const key = (k: string, more: KeyboardEventInit) => new KeyboardEvent("keydown", { key: k, cancelable: true, ...more });

describe("useSheetStructure", () => {
  it("offers rows, columns and cells for a selection of cells, with its counts", () => {
    const { structure } = make(cells);
    const items = structure.menuItems();
    expect(items.map((i) => i.id)).toEqual(expect.arrayContaining(["insert-cells", "delete-cells"]));
    expect(items.every((i) => !i.disabled && !/[{}]/.test(i.label))).toBe(true);
    expect(items.some((i) => i.label.includes("2 rows"))).toBe(true);
  });

  it("the keys open the dialog; its OK writes the chosen shift as one step", async () => {
    const { structure, written, steps } = make(cells);
    expect(structure.handleKey(key("-", { ctrlKey: true }))).toBe(true);
    expect(structure.dialog.value?.action).toBe("delete");
    structure.dialog.value!.choice = "shift-up";
    await structure.confirm();
    expect(written).toHaveBeenCalledTimes(1);
    expect(steps).toHaveLength(1);
    expect(structure.dialog.value).toBeNull();
  });

  it("says why cells were not moved", async () => {
    const refuse = () => Promise.reject({ kind: "invalid", message: "inserting cells (shift down) cuts through table 'T1'" });
    const { structure, said, steps } = make(cells, { shiftCells: refuse as never });
    structure.menuItems().find((i) => i.id === "insert-cells")!.run();
    structure.dialog.value!.choice = "shift-down";
    await structure.confirm();
    expect(said).toEqual([sheetText("canvas_shift_refused_table")]);
    expect(steps).toEqual([]);
  });
});
