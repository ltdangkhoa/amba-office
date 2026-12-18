// Row and column insert and delete, headless, over a fake file and a real edit history: whole
// rows/columns of a selection, the change for a selection, the menu entries, the keys, the
// "entire row or column" dialog, the write, its undo step and the refusals.
import { describe, expect, it } from "vitest";
import type { CellRect } from "../grid/geometry.js";
import { createEditHistory } from "./editHistory.js";
import type { CellShift, SheetRange, StructureAction, StructureAxis, StructureTransport } from "./editTransport.js";
import {
  changeFor,
  choiceShift,
  createStructureEdit,
  defaultStructureChoice,
  sheetInsertAllowed,
  shiftRefusalKey,
  structureDialogOptions,
  structureKeyAction,
  structureMenu,
  structureWhatKey,
  SHEET_COLS,
  SHEET_ROWS,
  wholeOf,
  type CellShiftChange,
  type StructureChange,
  type StructureEditOptions,
} from "./structureEdit.js";

const rect = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol) => ({ firstRow, firstCol, lastRow, lastCol });
const key = (k: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }> = {}) => ({ key: k, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...mods });
/** The last row and column of a sheet: header clicks select to them. */
const R = SHEET_ROWS - 1;
const C = SHEET_COLS - 1;
const tick = async (n = 4) => {
  for (let i = 0; i < n; i++) await new Promise((r) => setTimeout(r, 0));
};

describe("wholeOf", () => {
  const geo = (lastRow: number, lastCol: number) => ({ lastRow, lastCol });

  it("reads header selections (the sheet's full row or column range) as whole rows or columns", () => {
    expect(wholeOf(rect(2, 0, 3, C), geo(20, 5))).toBe("rows"); // 3:4
    expect(wholeOf(rect(0, 1, R, 1), geo(20, 5))).toBe("cols"); // B:B
    expect(wholeOf(rect(0, 2, R, 3))).toBe("cols"); // C:D, without a geometry
    expect(wholeOf(rect(2, 1), geo(20, 5))).toBeNull();
    // Before a layout nothing is whole.
    expect(wholeOf(rect(0, 1, R, 1), null)).toBeNull();
  });

  it("a range reaching the last used row or column is cells, not whole columns or rows (Excel)", () => {
    // Data ends at row 202, column F: C1:D202 and A1:F202 still get the shift dialog.
    expect(wholeOf(rect(0, 2, 201, 3), geo(201, 5))).toBeNull();
    expect(wholeOf(rect(0, 0, 201, 5), geo(201, 5))).toBeNull();
    expect(wholeOf(rect(4, 0, 6, 5), geo(201, 5))).toBeNull();
    // Past the used range but short of the sheet's end: still cells.
    expect(wholeOf(rect(0, 2, 230, 3), geo(201, 5))).toBeNull();
    expect(wholeOf(rect(0, 0, 0, 3), geo(-1, -1))).toBeNull();
    expect(wholeOf(rect(0, 0), geo(0, 0))).toBeNull();
  });

  it("a single row or column header is whole even on a one-row or one-column sheet", () => {
    expect(wholeOf(rect(0, 0, 0, C), geo(0, 1))).toBe("rows"); // 1:1
    expect(wholeOf(rect(0, 0, R, 0), geo(9, 0))).toBe("cols"); // A:A
  });

  it("the whole sheet (the corner, A1:XFD1048576) is whole rows", () => {
    expect(wholeOf(rect(0, 0, R, C), geo(201, 5))).toBe("rows");
    expect(structureMenu(rect(0, 0, R, C), geo(201, 5)).map((e) => e.id)).toEqual(["insert-rows-above", "insert-rows-below", "delete-rows"]);
  });
});

describe("changeFor, the menu and the keys", () => {
  it("inserts before the selection or after it, deletes it, counting its rows or columns", () => {
    const r = rect(2, 1, 4, 3); // B3:D5
    expect(changeFor(r, "rows", "insert")).toEqual({ axis: "rows", action: "insert", at: 2, count: 3 });
    expect(changeFor(r, "rows", "insert", true)).toEqual({ axis: "rows", action: "insert", at: 5, count: 3 });
    expect(changeFor(r, "cols", "insert", true)).toEqual({ axis: "cols", action: "insert", at: 4, count: 3 });
    expect(changeFor(r, "cols", "delete", true)).toEqual({ axis: "cols", action: "delete", at: 1, count: 3 });
  });

  it("names one or more rows and columns", () => {
    expect([structureWhatKey("rows", 1), structureWhatKey("rows", 2), structureWhatKey("cols", 1), structureWhatKey("cols", 3)]).toEqual([
      "canvas_what_row",
      "canvas_what_rows",
      "canvas_what_col",
      "canvas_what_cols",
    ]);
  });

  it("row headers get the rows' entries, column headers the columns', cells all six", () => {
    const geo = { lastRow: 9, lastCol: 4 };
    const ids = (r: CellRect) => structureMenu(r, geo).map((e) => e.id);
    expect(ids(rect(1, 0, 1, C))).toEqual(["insert-rows-above", "insert-rows-below", "delete-rows"]);
    expect(ids(rect(0, 1, R, 1))).toEqual(["insert-cols-left", "insert-cols-right", "delete-cols"]);
    expect(ids(rect(1, 2, 2, 3))).toEqual(["insert-rows-above", "insert-rows-below", "insert-cols-left", "insert-cols-right", "delete-rows", "delete-cols"]);
    const below = structureMenu(rect(1, 0, 1, C), geo)[1];
    expect(below).toEqual({ id: "insert-rows-below", labelKey: "canvas_menu_insert_below", whatKey: "canvas_what_row", n: 1, icon: "mdi:table-row-plus-after", change: { axis: "rows", action: "insert", at: 2, count: 1 } });
    const delCols = structureMenu(rect(1, 2, 2, 3), geo).at(-1)!;
    expect(delCols).toMatchObject({ labelKey: "canvas_menu_delete", whatKey: "canvas_what_cols", n: 2, change: { axis: "cols", action: "delete", at: 2, count: 2 } });
  });

  it("⌘⇧= / Ctrl+Shift+= / Ctrl++ insert, ⌘- / Ctrl+- delete; ⌥, no modifier or ⇧- are not structure keys", () => {
    expect(structureKeyAction(key("=", { metaKey: true, shiftKey: true }))).toBe("insert");
    expect(structureKeyAction(key("=", { ctrlKey: true, shiftKey: true }))).toBe("insert");
    expect(structureKeyAction(key("+", { ctrlKey: true }))).toBe("insert");
    expect(structureKeyAction(key("-", { metaKey: true }))).toBe("delete");
    expect(structureKeyAction(key("-", { ctrlKey: true }))).toBe("delete");
    expect(structureKeyAction(key("=", { metaKey: true }))).toBeNull();
    expect(structureKeyAction(key("-", { metaKey: true, shiftKey: true }))).toBeNull();
    expect(structureKeyAction(key("-", { metaKey: true, altKey: true }))).toBeNull();
    expect(structureKeyAction(key("-"))).toBeNull();
    expect(structureKeyAction(key("v", { metaKey: true }))).toBeNull();
  });
});

/** A fake file: every accepted write bumps the version and keeps a revision. */
function setup(over: Partial<StructureEditOptions> = {}, withShift = false) {
  let version = 1;
  const calls = { structure: [] as Array<[string, StructureAxis, StructureAction, number, number, string]>, reverts: [] as Array<[string, string]>, shifts: [] as Array<[string, SheetRange, CellShift, string]> };
  const f = { refuse: null as unknown, revision: true };
  const transport = {
    async writeCells(): Promise<never> {
      throw new Error("not used");
    },
    async changeStructure(sheet: string, axis: StructureAxis, action: StructureAction, at: number, count: number, base: string) {
      calls.structure.push([sheet, axis, action, at, count, base]);
      if (f.refuse) {
        const e = f.refuse;
        f.refuse = null;
        throw e;
      }
      version++;
      return { fileVersion: `v${version}`, revisionId: f.revision ? `rev${version - 1}` : null, recalculated: 0 };
    },
    async revertOwnerEdit(id: string, base: string) {
      calls.reverts.push([id, base]);
      version++;
      return { fileVersion: `v${version}`, revisionId: `undo${version}` };
    },
  };
  const shiftCells = async (sheet: string, range: SheetRange, shift: CellShift, base: string) => {
    calls.shifts.push([sheet, range, shift, base]);
    if (f.refuse) {
      const e = f.refuse;
      f.refuse = null;
      throw e;
    }
    version++;
    return { fileVersion: `v${version}`, revisionId: f.revision ? `rev${version - 1}` : null, recalculated: 0 };
  };
  if (withShift) Object.assign(transport, { shiftCells });
  const historyNotices: string[] = [];
  const history = createEditHistory({ transport, fileVersion: () => "v1", sheetName: () => "KQKD", reload: () => {}, notify: (k, p) => historyNotices.push(p?.error ? `${k}: ${p.error}` : k) });
  const g = { sel: rect(1, 0, 1, C), editable: true, readOnly: false, editing: false, sheet: "KQKD" as string | undefined };
  const notices: Array<[string, StructureChange | undefined]> = [];
  const cellNotices: Array<[string, CellShiftChange | undefined]> = [];
  const edit = createStructureEdit({
    transport: transport as StructureTransport,
    writer: history,
    geometry: () => ({ lastRow: 9, lastCol: 4 }),
    sheetName: () => g.sheet,
    selection: () => g.sel,
    editable: () => g.editable,
    readOnly: () => g.readOnly,
    editing: () => g.editing,
    saving: () => history.state().saving,
    notify: (k, c, cells) => (cells ? cellNotices.push([k, cells]) : notices.push([k, c])),
    ...over,
  });
  const states: unknown[] = [];
  edit.onChange((s) => states.push(s));
  return { edit, history, calls, f, g, notices, cellNotices, historyNotices, states };
}

describe("the whole sheet", () => {
  const geo = { lastRow: 201, lastCol: 5 };

  it("greys out the inserts and keeps one delete that clears every row", () => {
    const menu = structureMenu(rect(0, 0, R, C), geo);
    expect(menu.map((e) => [e.id, e.disabled ?? false])).toEqual([
      ["insert-rows-above", true],
      ["insert-rows-below", true],
      ["delete-rows", false],
    ]);
    expect(menu[2].change).toEqual({ axis: "rows", action: "delete", at: 0, count: SHEET_ROWS });
    expect(sheetInsertAllowed(rect(0, 0, R, C))).toBe(false);
    // Whole rows, whole columns and cells still insert.
    expect(sheetInsertAllowed(rect(0, 0, 0, C))).toBe(true);
    expect(sheetInsertAllowed(rect(0, 0, R, 3))).toBe(true);
    expect(structureMenu(rect(0, 1, R, 1), geo).some((e) => e.disabled)).toBe(false);
    expect(structureMenu(rect(2, 2, 4, 4), geo).some((e) => e.disabled)).toBe(false);
  });
});

describe("createStructureEdit", () => {
  it("on the whole sheet ⌘⇧= does nothing, Insert… does not open, ⌘- clears the sheet as one delete", async () => {
    const { edit, calls, g, notices } = setup();
    g.sel = rect(0, 0, R, C);
    expect(edit.handleKey(key("=", { metaKey: true, shiftKey: true }))).toBe(true);
    expect(edit.handleKey(key("+", { ctrlKey: true }))).toBe(true);
    await tick();
    expect(calls.structure).toEqual([]);
    expect(edit.state().dialog).toBeNull();
    edit.openDialog("insert");
    expect(edit.state().dialog).toBeNull();
    // A disabled entry's change is refused even when run directly.
    expect(await edit.run(edit.menu()[0].change)).toBe(false);
    expect(calls.structure).toEqual([]);
    expect(edit.handleKey(key("-", { metaKey: true }))).toBe(true);
    await tick();
    expect(calls.structure).toEqual([["KQKD", "rows", "delete", 0, SHEET_ROWS, "v1"]]);
    expect(notices[0]).toEqual(["canvas_deleted", { axis: "rows", action: "delete", at: 0, count: SHEET_ROWS }]);
  });

  it("a row header's entries insert and delete whole rows; undo reverts the snapshot, redo runs it again", async () => {
    const { edit, history, calls, notices } = setup();
    const menu = edit.menu();
    expect(menu.map((e) => e.id)).toEqual(["insert-rows-above", "insert-rows-below", "delete-rows"]);
    expect(await edit.run(menu[1].change)).toBe(true);
    expect(calls.structure[0]).toEqual(["KQKD", "rows", "insert", 2, 1, "v1"]);
    expect(notices[0]).toEqual(["canvas_inserted", { axis: "rows", action: "insert", at: 2, count: 1 }]);
    await edit.run(edit.menu()[2].change);
    expect(calls.structure[1]).toEqual(["KQKD", "rows", "delete", 1, 1, "v2"]);
    expect(notices[1][0]).toBe("canvas_deleted");
    expect(history.state().undoStack).toHaveLength(2);
    await history.undo();
    expect(calls.reverts).toEqual([["rev2", "v3"]]);
    await history.redo();
    expect(calls.structure[2]).toEqual(["KQKD", "rows", "delete", 1, 1, "v4"]);
    // Redo's write has its own revision: undo again reverts that one.
    await history.undo();
    expect(calls.reverts[1]).toEqual(["rev4", "v5"]);
  });

  it("⌘⇧= on whole columns inserts at once; ⌘- on cells asks entire row or column", async () => {
    const { edit, calls, g, notices, states } = setup();
    g.sel = rect(0, 1, R, 1); // column B
    expect(edit.handleKey(key("=", { metaKey: true, shiftKey: true }))).toBe(true);
    await tick();
    expect(calls.structure[0]).toEqual(["KQKD", "cols", "insert", 1, 1, "v1"]);
    expect(edit.state().dialog).toBeNull();

    g.sel = rect(1, 2, 2, 3); // C2:D3
    expect(edit.handleKey(key("-", { ctrlKey: true }))).toBe(true);
    // Without `shiftCells` in the transport, only entire rows or columns are offered.
    expect(edit.state().dialog).toEqual({ action: "delete", choice: "rows" });
    expect(edit.dialogOptions().map((x) => x.choice)).toEqual(["rows", "cols"]);
    edit.setDialogChoice("shift-up");
    expect(edit.state().dialog).toEqual({ action: "delete", choice: "rows" });
    edit.setDialogChoice("cols");
    expect(edit.state().dialog).toEqual({ action: "delete", choice: "cols" });
    expect(await edit.confirm()).toBe(true);
    expect(edit.state().dialog).toBeNull();
    expect(calls.structure[1]).toEqual(["KQKD", "cols", "delete", 2, 2, "v2"]);
    expect(notices.at(-1)).toEqual(["canvas_deleted", { axis: "cols", action: "delete", at: 2, count: 2 }]);
    // The host's own choice wins over the state's (a v-model on a copy).
    edit.handleKey(key("=", { metaKey: true, shiftKey: true }));
    await edit.confirm("cols");
    expect(calls.structure[2]).toEqual(["KQKD", "cols", "insert", 2, 2, "v3"]);
    // Cancel closes the dialog without a write; OK without a dialog does nothing.
    edit.handleKey(key("-", { metaKey: true }));
    edit.cancel();
    expect(edit.state().dialog).toBeNull();
    expect(await edit.confirm()).toBe(false);
    expect(calls.structure).toHaveLength(3);
    expect(states.length).toBeGreaterThan(0);
  });

  it("keys: other keys, no editable file or an open editor are not handled; read-only gets the busy notice", async () => {
    const { edit, calls, g, notices } = setup();
    expect(edit.handleKey(key("v", { metaKey: true }))).toBe(false);
    g.editing = true;
    expect(edit.handleKey(key("-", { metaKey: true }))).toBe(false);
    g.editing = false;
    g.editable = false;
    expect(edit.handleKey(key("-", { metaKey: true }))).toBe(false);
    expect(edit.menu()).toEqual([]);
    g.editable = true;
    g.readOnly = true;
    expect(edit.handleKey(key("=", { metaKey: true, shiftKey: true }))).toBe(true);
    expect(notices).toEqual([["canvas_edit_busy_notice", undefined]]);
    expect(edit.canEdit()).toBe(false);
    // Entries are still listed (the host disables them).
    expect(edit.menu()).toHaveLength(3);
    expect(await edit.run(changeFor(g.sel, "rows", "insert"))).toBe(false);
    await tick();
    expect(calls.structure).toHaveLength(0);
  });

  it("no sheet, an open editor or a write in flight: nothing runs", async () => {
    const { edit, calls, g } = setup();
    g.sheet = undefined;
    expect(await edit.run(changeFor(g.sel, "rows", "insert"))).toBe(false);
    g.sheet = "KQKD";
    g.editing = true;
    expect(await edit.run(changeFor(g.sel, "rows", "insert"))).toBe(false);
    g.editing = false;
    const first = edit.run(changeFor(g.sel, "rows", "insert"));
    expect(await edit.run(changeFor(g.sel, "rows", "delete"))).toBe(false);
    expect(await first).toBe(true);
    expect(calls.structure).toHaveLength(1);
  });

  it("a refused insert (a table header) shows the reason and records no undo step", async () => {
    const { edit, history, f, notices, historyNotices } = setup();
    f.refuse = { kind: "invalid", message: "deleting rows through the header or columns of table 'T' is not supported" };
    expect(await edit.run(edit.menu()[2].change)).toBe(false);
    expect(historyNotices.at(-1)).toContain("table 'T' is not supported");
    expect(notices).toEqual([]);
    expect(history.state().undoStack).toHaveLength(0);
  });

  it("a write without a revision keeps no undo step", async () => {
    const { edit, history, f } = setup();
    f.revision = false;
    expect(await edit.run(edit.menu()[0].change)).toBe(true);
    expect(history.state().undoStack).toHaveLength(0);
  });
});

describe("insert / delete cells with a shift (Excel's dialog)", () => {
  it("offers Excel's options in Excel's order, starting on the shift the selection's shape suggests", () => {
    expect(structureDialogOptions("insert").map((x) => [x.choice, x.labelKey])).toEqual([
      ["shift-right", "canvas_structure_shift_right"],
      ["shift-down", "canvas_structure_shift_down"],
      ["rows", "canvas_structure_entire_row"],
      ["cols", "canvas_structure_entire_col"],
    ]);
    expect(structureDialogOptions("delete").map((x) => x.choice)).toEqual(["shift-left", "shift-up", "rows", "cols"]);
    expect(structureDialogOptions("delete", false).map((x) => x.choice)).toEqual(["rows", "cols"]);
    expect(defaultStructureChoice("insert", rect(1, 1))).toBe("shift-down");
    expect(defaultStructureChoice("insert", rect(1, 1, 4, 2))).toBe("shift-right");
    expect(defaultStructureChoice("delete", rect(1, 1, 1, 3))).toBe("shift-up");
    expect(defaultStructureChoice("delete", rect(1, 1, 5, 1))).toBe("shift-left");
    expect(defaultStructureChoice("delete", rect(1, 1, 5, 1), false)).toBe("rows");
    expect([choiceShift("shift-right"), choiceShift("shift-up"), choiceShift("rows")]).toEqual(["right", "up", null]);
  });

  it("the dialog's shift inserts or deletes the selected cells in one write and one undo step", async () => {
    const { edit, calls, g, cellNotices, history } = setup({}, true);
    g.sel = rect(1, 2, 2, 3); // C2:D3
    expect(edit.handleKey(key("=", { metaKey: true, shiftKey: true }))).toBe(true);
    expect(edit.state().dialog).toEqual({ action: "insert", choice: "shift-down" });
    expect(edit.dialogOptions()).toHaveLength(4);
    edit.setDialogChoice("shift-right");
    expect(await edit.confirm()).toBe(true);
    expect(calls.shifts[0]).toEqual(["KQKD", rect(1, 2, 2, 3), "right", "v1"]);
    expect(calls.structure).toHaveLength(0);
    expect(cellNotices[0]).toEqual(["canvas_cells_inserted", { range: rect(1, 2, 2, 3), shift: "right" }]);
    await history.undo();
    expect(calls.reverts).toEqual([["rev1", "v2"]]);
    await history.redo();
    expect(calls.shifts[1]).toEqual(["KQKD", rect(1, 2, 2, 3), "right", "v3"]);
    // Delete, the host's choice passed to OK; entire rows still go through changeStructure.
    edit.handleKey(key("-", { metaKey: true }));
    expect(await edit.confirm("shift-up")).toBe(true);
    expect(calls.shifts[2]).toEqual(["KQKD", rect(1, 2, 2, 3), "up", "v4"]);
    expect(cellNotices.at(-1)![0]).toBe("canvas_cells_deleted");
    edit.handleKey(key("-", { metaKey: true }));
    expect(await edit.confirm("rows")).toBe(true);
    expect(calls.structure[0]).toEqual(["KQKD", "rows", "delete", 1, 2, "v5"]);
    // A choice of the other action is not run.
    edit.handleKey(key("-", { metaKey: true }));
    expect(await edit.confirm("shift-right")).toBe(false);
    expect(calls.shifts).toHaveLength(3);
  });

  it("a range to the last used row or column asks how to shift; header selections insert and delete at once (Excel)", async () => {
    // Data ends at F202.
    const { edit, calls, g } = setup({ geometry: () => ({ lastRow: 201, lastCol: 5 }) }, true);
    g.sel = rect(0, 2, 201, 3); // C1:D202
    expect(edit.handleKey(key("=", { metaKey: true, shiftKey: true }))).toBe(true);
    expect(edit.state().dialog).toEqual({ action: "insert", choice: "shift-right" });
    edit.cancel();
    g.sel = rect(0, 0, 201, 5); // A1:F202
    expect(edit.handleKey(key("-", { metaKey: true }))).toBe(true);
    expect(edit.state().dialog?.action).toBe("delete");
    expect(edit.menu()).toHaveLength(6);
    edit.cancel();
    await tick();
    expect(calls.structure).toHaveLength(0);
    // C:D from the column headers: whole columns, no dialog.
    g.sel = rect(0, 2, R, 3);
    edit.handleKey(key("=", { metaKey: true, shiftKey: true }));
    await tick();
    expect(edit.state().dialog).toBeNull();
    expect(calls.structure[0]).toEqual(["KQKD", "cols", "insert", 2, 2, "v1"]);
    // 5:7 from the row headers: whole rows, no dialog.
    g.sel = rect(4, 0, 6, C);
    edit.handleKey(key("-", { ctrlKey: true }));
    await tick();
    expect(edit.state().dialog).toBeNull();
    expect(calls.structure[1]).toEqual(["KQKD", "rows", "delete", 4, 3, "v2"]);
    // The whole sheet: entire rows.
    g.sel = rect(0, 0, R, C);
    edit.handleKey(key("-", { ctrlKey: true }));
    await tick();
    expect(edit.state().dialog).toBeNull();
    expect(calls.structure[2]).toEqual(["KQKD", "rows", "delete", 0, SHEET_ROWS, "v3"]);
  });

  it("openDialog opens it from a menu; read-only gets the busy notice; no editable file or an open editor do nothing", () => {
    const { edit, g, notices } = setup({}, true);
    g.sel = rect(1, 1, 6, 1);
    edit.openDialog("delete");
    expect(edit.state().dialog).toEqual({ action: "delete", choice: "shift-left" });
    edit.cancel();
    g.readOnly = true;
    edit.openDialog("insert");
    expect(edit.state().dialog).toBeNull();
    expect(notices.at(-1)).toEqual(["canvas_edit_busy_notice", undefined]);
    g.readOnly = false;
    g.editing = true;
    edit.openDialog("insert");
    g.editing = false;
    g.editable = false;
    edit.openDialog("insert");
    expect(edit.state().dialog).toBeNull();
  });

  it("a refused shift shows its reason's notice and records no step; other refusals go to the writer", async () => {
    const { edit, f, notices, historyNotices, history } = setup({}, true);
    f.refuse = { kind: "invalid", message: "inserting cells (shift down) would move cells of table 'T' (A1:B3); Excel does not shift cells in a table" };
    expect(await edit.shiftCells(rect(1, 0), "down")).toBe(false);
    expect(notices.at(-1)).toEqual(["canvas_shift_refused_table", undefined]);
    expect(historyNotices).toEqual([]);
    expect(history.state().undoStack).toHaveLength(0);
    f.refuse = { kind: "invalid", message: "disk full" };
    expect(await edit.shiftCells(rect(1, 0), "down")).toBe(false);
    expect(historyNotices).toHaveLength(1);
    // Without the transport call, nothing runs.
    const { edit: plain, calls } = setup();
    expect(await plain.shiftCells(rect(1, 0), "down")).toBe(false);
    expect(calls.shifts).toHaveLength(0);
  });

  it("shiftRefusalKey reads the engine's reasons", () => {
    const m = (rest: string) => `deleting cells (shift up) ${rest}`;
    expect(shiftRefusalKey(m("would move cells of table 'Bảng 1' (A1:B3)"))).toBe("canvas_shift_refused_table");
    expect(shiftRefusalKey(m("would cut table 'Bảng 1' (A1:B3); select the table's whole width"))).toBe("canvas_shift_refused_table");
    expect(shiftRefusalKey(m("would delete the header row of table 'T' (A1:B3)"))).toBe("canvas_shift_refused_table");
    expect(shiftRefusalKey(m("would delete every column of table 'T' (A1:B3); delete the table, or delete its entire columns, instead"))).toBe("canvas_shift_refused_table");
    expect(shiftRefusalKey(`inserting cells (shift right) would cut table 'T' (A1:B3); this operation is not allowed: it would shift only part of the table's cells`)).toBe("canvas_shift_refused_table");
    expect(shiftRefusalKey(m("would move only part of the picture, shape or chart at B3:C6: it reaches outside the shifted cells"))).toBe("canvas_shift_refused_object");
    expect(shiftRefusalKey(m("would move cells of the pivot table at A3:B8"))).toBe("canvas_shift_refused_pivot");
    expect(shiftRefusalKey(m("would cut the array formula or dynamic array spill at G1:G3"))).toBe("canvas_shift_refused_array");
    expect(shiftRefusalKey(m("would cut the merged cells A2:A4"))).toBe("canvas_shift_refused_merge");
    expect(shiftRefusalKey(m("would cut a conditional format range A2:B5: only part of it would move"))).toBe("canvas_shift_refused_rule");
    expect(shiftRefusalKey(m("would cut the autofilter range G1:H6: only part of it would move"))).toBe("canvas_shift_refused_rule");
    expect(shiftRefusalKey("inserting cells (shift right) would push non-empty cells off the end of the sheet (XFD1)")).toBe("canvas_shift_refused_end");
    expect(shiftRefusalKey("this edit would turn 1 formula(s) into #REF! errors")).toBeNull();
    expect(shiftRefusalKey("cut refused [table]")).toBeNull();
  });
});
