// Tables that grow as the user types: Tab on a table's last cell (selection key, cell editor
// commit) adds a table row through `addTableRow`, one undo step; Enter does not.
import { describe, expect, it } from "vitest";
import { createCellEditor, type CellEditorKey } from "./cellEditor.js";
import { createEditHistory } from "./editHistory.js";
import type { SpreadsheetCellEditResult, SpreadsheetCellInput } from "./editTransport.js";
import { initialSelection, moveSelection, selectCell, selectionKeyAction, type SelectionAxis, type SelectionGeometry, type SelectionState } from "./selectionModel.js";
import { createTableEdit, tableAt, tableColumnFillAt, tableExpandAt, tableExpandForBlock, tableLastDataRow, tableMenuAt, tableRowAtTab, type EditTable } from "./tableEdit.js";

const axis = (count: number): SelectionAxis => ({
  count,
  hidden: () => false,
  nextVisible: (i) => i,
  prevVisible: (i) => i,
  step: (i, n) => Math.max(0, Math.min(count - 1, i + n)),
});
const GEO: SelectionGeometry = { rows: axis(100), cols: axis(26), lastRow: 99, lastCol: 25, mergeAt: () => null, expand: (r) => r };

/** Sales on B2:D6 (header row 2, data 3–6); Costs on F2:G8 with a totals row 8. */
const SALES: EditTable = { name: "Sales", range: { firstRow: 1, firstCol: 1, lastRow: 5, lastCol: 3 }, headerRows: 1, totalsRows: 0 };
const COSTS: EditTable = { name: "Costs", range: { firstRow: 1, firstCol: 5, lastRow: 7, lastCol: 6 }, headerRows: 1, totalsRows: 1 };
const TABLES = [SALES, COSTS];

describe("tableRowAtTab", () => {
  it("is the bottom-right data cell of a table only", () => {
    expect(tableRowAtTab(TABLES, { row: 5, col: 3 })).toEqual({ table: "Sales", row: 6, col: 1 });
    expect(tableRowAtTab(TABLES, { row: 6, col: 6 })).toEqual({ table: "Costs", row: 7, col: 5 });
    // Not the totals row, another column, a header, or outside.
    expect(tableRowAtTab(TABLES, { row: 7, col: 6 })).toBeNull();
    expect(tableRowAtTab(TABLES, { row: 5, col: 2 })).toBeNull();
    expect(tableRowAtTab(TABLES, { row: 1, col: 3 })).toBeNull();
    expect(tableRowAtTab(TABLES, { row: 9, col: 9 })).toBeNull();
    expect(tableRowAtTab(null, { row: 5, col: 3 })).toBeNull();
  });

  it("reads tables and their last data row", () => {
    expect(tableAt(TABLES, 3, 2)?.name).toBe("Sales");
    expect(tableAt(TABLES, 0, 0)).toBeNull();
    expect(tableLastDataRow(COSTS)).toBe(6);
    expect(tableLastDataRow({ ...SALES, range: { ...SALES.range, lastRow: 1 } })).toBe(-1);
  });
});

describe("selectionKeyAction with tables", () => {
  const at = (row: number, col: number): SelectionState => selectCell(GEO, initialSelection(), row, col);
  const act = (s: SelectionState, key: string, mods = {}) => selectionKeyAction({ key, ...mods }, GEO, s, () => 10, TABLES);

  it("Tab on the last cell adds a table row", () => {
    expect(act(at(5, 3), "Tab")).toEqual({ kind: "addTableRow", table: "Sales", row: 6, col: 1 });
  });

  it("anything else moves as before", () => {
    expect(act(at(5, 3), "Tab", { shiftKey: true })).toMatchObject({ kind: "move", dc: -1 });
    expect(act(at(5, 3), "Enter")).toMatchObject({ kind: "move", dr: 1 });
    expect(act(at(4, 3), "Tab")).toMatchObject({ kind: "move", dc: 1 });
    // A range selected: Tab moves.
    const range = selectCell(GEO, at(4, 2), 5, 3, true);
    expect(act(range, "Tab")).toMatchObject({ kind: "move" });
    // Without tables: the old move.
    expect(selectionKeyAction({ key: "Tab" }, GEO, at(5, 3), () => 10)).toMatchObject({ kind: "move", dc: 1 });
  });
});

function setup(refuseFill = false) {
  let n = 1;
  const calls: string[] = [];
  const notices: string[] = [];
  const transport = {
    async writeCells(_sheet: string, cells: SpreadsheetCellInput[], base: string): Promise<SpreadsheetCellEditResult> {
      calls.push(`write ${cells.map((c) => `${c.row},${c.col}=${c.value}`).join(" ")} @${base}`);
      n += 1;
      return { fileVersion: `v${n}`, revisionId: `r${n}`, cells: cells.map((c) => ({ ...c, previous: "" })), recalculated: 0 };
    },
    async revertOwnerEdit(id: string, base: string) {
      calls.push(`revert ${id} @${base}`);
      n += 1;
      return { fileVersion: `v${n}`, revisionId: `r${n}` };
    },
    async expandTable(sheet: string, table: string, row: number, col: number, base: string) {
      calls.push(`expandTable ${sheet} ${table} ${row},${col} @${base}`);
      n += 1;
      return { fileVersion: `v${n}`, revisionId: `r${n}`, recalculated: 0 };
    },
    async fillTableColumn(sheet: string, table: string, row: number, col: number, overwrite: boolean, base: string) {
      calls.push(`fillTableColumn ${sheet} ${table} ${row},${col} ${overwrite} @${base}`);
      n += 1;
      if (refuseFill) throw { kind: "invalid", message: "2 other cell(s) of the column hold values" };
      return { fileVersion: `v${n}`, revisionId: `r${n}`, recalculated: 0 };
    },
    async insertTableRows(sheet: string, table: string, row: number, col: number, count: number, below: boolean, base: string) {
      calls.push(`insertTableRows ${sheet} ${table} ${row},${col} ${count} ${below} @${base}`);
      n += 1;
      return { fileVersion: `v${n}`, revisionId: `r${n}`, recalculated: 0 };
    },
    async deleteTableRows(sheet: string, table: string, r: { firstRow: number; lastRow: number }, base: string) {
      calls.push(`deleteTableRows ${sheet} ${table} ${r.firstRow}-${r.lastRow} @${base}`);
      n += 1;
      return { fileVersion: `v${n}`, revisionId: `r${n}`, recalculated: 0 };
    },
    async insertTableColumns(sheet: string, table: string, row: number, col: number, count: number, right: boolean, base: string) {
      calls.push(`insertTableColumns ${sheet} ${table} ${row},${col} ${count} ${right} @${base}`);
      n += 1;
      return { fileVersion: `v${n}`, revisionId: `r${n}`, recalculated: 0 };
    },
    async deleteTableColumns(sheet: string, table: string, r: { firstCol: number; lastCol: number }, allow: boolean, base: string) {
      calls.push(`deleteTableColumns ${sheet} ${table} ${r.firstCol}-${r.lastCol} ${allow} @${base}`);
      n += 1;
      return { fileVersion: `v${n}`, revisionId: `r${n}`, recalculated: 0 };
    },
    async addTableRow(sheet: string, table: string, base: string) {
      calls.push(`addTableRow ${sheet} ${table} @${base}`);
      n += 1;
      return { fileVersion: `v${n}`, revisionId: `r${n}`, recalculated: 0 };
    },
  };
  let sel: SelectionState = selectCell(GEO, initialSelection(), 5, 3);
  let version = "v1";
  const history = createEditHistory({
    transport,
    fileVersion: () => version,
    sheetName: () => "S",
    reload: () => {},
    notify: (key: string) => notices.push(key),
  });
  const tables = createTableEdit({
    transport,
    writer: history,
    sheetName: () => "S",
    canEdit: () => !history.readOnly() && !history.state().saving,
    select: (row, col) => (sel = selectCell(GEO, sel, row, col)),
  });
  const ed = createCellEditor<CellEditorKey>({
    history,
    sheetName: () => "S",
    active: () => sel.active,
    cellAt: () => null,
    editable: () => true,
    move: (dr, dc) => (sel = moveSelection(GEO, sel, dr, dc)),
    focusGrid: () => {},
    tableRowAtTab: (row, col) => {
      const t = tableRowAtTab(TABLES, { row, col });
      return t ? () => tables.addRow(t.table, t.row, t.col) : null;
    },
    tableExpandAt: (row, col) => {
      const t = tableExpandAt(TABLES, row, col);
      return t ? () => tables.expand(t, row, col) : null;
    },
    tableColumnFillAt: (row, col) => {
      const t = tableColumnFillAt(TABLES, row, col);
      return t ? () => tables.fillColumn(t, row, col) : null;
    },
  });
  return { ed, history, tables, calls, notices, sel: () => sel, setSel: (row: number, col: number) => (sel = selectCell(GEO, sel, row, col)), setVersion: (v: string) => (version = v) };
}

describe("createTableEdit", () => {
  it("adds the row, selects its first cell, and undoes by reverting the revision", async () => {
    const t = setup();
    expect(t.tables.canAddRow()).toBe(true);
    expect(await t.tables.addRow("Sales", 6, 1)).toBe(true);
    expect(t.calls).toEqual(["addTableRow S Sales @v1"]);
    expect(t.sel().active).toEqual({ row: 6, col: 1 });
    await t.history.undo();
    expect(t.calls[1]).toMatch(/^revert r2 @/);
    await t.history.redo();
    expect(t.calls[2]).toMatch(/^addTableRow S Sales @/);
  });

  it("does nothing without the transport call", async () => {
    const history = createEditHistory({ transport: { writeCells: async () => ({}) as never, revertOwnerEdit: async () => ({}) as never }, fileVersion: () => "v1", sheetName: () => "S", reload: () => {}, notify: () => {} });
    const te = createTableEdit({ transport: { revertOwnerEdit: async () => ({}) as never }, writer: history, sheetName: () => "S", canEdit: () => true, select: () => {} });
    expect(te.canAddRow()).toBe(false);
    expect(await te.addRow("Sales", 6, 1)).toBe(false);
  });
});

describe("cell editor Tab on a table's last cell", () => {
  it("writes the cell, then adds the row and goes to its first cell", async () => {
    const t = setup();
    t.ed.open("7");
    await t.ed.commit("right");
    expect(t.calls[0]).toMatch(/^write 5,3=7 @v1/);
    expect(t.calls[1]).toMatch(/^addTableRow S Sales @/);
    expect(t.sel().active).toEqual({ row: 6, col: 1 });
  });

  it("Enter commits and moves down without a row", async () => {
    const t = setup();
    t.ed.open("7");
    await t.ed.commit("down");
    expect(t.calls).toHaveLength(1);
    expect(t.sel().active).toEqual({ row: 6, col: 3 });
  });

  it("an unchanged Tab still adds the row", async () => {
    const t = setup();
    t.ed.open();
    await t.ed.commit("right");
    expect(t.calls).toEqual(["addTableRow S Sales @v1"]);
    expect(t.sel().active).toEqual({ row: 6, col: 1 });
  });
});

describe("auto-expansion (a value typed next to a table)", () => {
  it("tableExpandAt: the row below (no totals row) or the column right of a table", () => {
    expect(tableExpandAt(TABLES, 6, 2)).toBe("Sales");
    expect(tableExpandAt(TABLES, 1, 4)).toBe("Sales");
    expect(tableExpandAt(TABLES, 5, 4)).toBe("Sales");
    expect(tableExpandAt(TABLES, 3, 7)).toBe("Costs");
    // Below a table with a totals row, diagonal, inside, far away.
    expect(tableExpandAt(TABLES, 8, 5)).toBeNull();
    expect(tableExpandAt(TABLES, 6, 4)).toBeNull();
    expect(tableExpandAt(TABLES, 3, 2)).toBeNull();
    expect(tableExpandAt(TABLES, 20, 20)).toBeNull();
    expect(tableExpandAt([SALES], 0, 0)).toBeNull();
    expect(tableExpandAt(null, 6, 2)).toBeNull();
  });

  it("the commit writes the value, then grows the table as its own undo step", async () => {
    const t = setup();
    t.setSel(6, 2);
    t.ed.open("x");
    await t.ed.commit("down");
    expect(t.calls).toEqual(["write 6,2=x @v1", "expandTable S Sales 6,2 @v2"]);
    expect(t.sel().active).toEqual({ row: 7, col: 2 });
    // Undo takes the expansion back first, the value stays.
    await t.history.undo();
    expect(t.calls[2]).toMatch(/^revert r3 @/);
    expect(t.history.state().undoStack).toHaveLength(1);
  });

  it("an emptied cell or an unchanged one does not grow the table", async () => {
    const t = setup();
    t.setSel(6, 2);
    t.ed.open("");
    await t.ed.commit("down");
    t.setSel(1, 4);
    t.ed.open();
    await t.ed.commit(null);
    expect(t.calls).toEqual([]);
  });
});

describe("calculated column autofill (a formula typed into a table column)", () => {
  it("tableColumnFillAt: data cells of a table only", () => {
    expect(tableColumnFillAt(TABLES, 3, 2)).toBe("Sales");
    expect(tableColumnFillAt(TABLES, 6, 6)).toBe("Costs");
    // Header, totals row, outside.
    expect(tableColumnFillAt(TABLES, 1, 2)).toBeNull();
    expect(tableColumnFillAt(TABLES, 7, 6)).toBeNull();
    expect(tableColumnFillAt(TABLES, 6, 2)).toBeNull();
  });

  it("a formula commit fills the column as its own undo step", async () => {
    const t = setup();
    t.setSel(3, 2);
    t.ed.open("=B4*2");
    await t.ed.commit("down");
    expect(t.calls).toEqual(["write 3,2==B4*2 @v1", "fillTableColumn S Sales 3,2 false @v2"]);
    expect(t.history.state().undoStack).toHaveLength(2);
    await t.history.undo();
    expect(t.calls[2]).toMatch(/^revert r3 @/);
    expect(t.history.state().undoStack).toHaveLength(1);
  });

  it("a value is not a formula; a column holding values stays as typed, silently", async () => {
    const t = setup();
    t.setSel(3, 2);
    t.ed.open("12");
    await t.ed.commit("down");
    expect(t.calls).toEqual(["write 3,2=12 @v1"]);
    const r = setup(true);
    r.setSel(3, 2);
    r.ed.open("=1+1");
    await r.ed.commit("down");
    expect(r.calls[1]).toMatch(/^fillTableColumn/);
    expect(r.history.state().undoStack).toHaveLength(1);
    expect(r.notices).toEqual([]);
  });
});

describe("table menu (insert / delete table rows and columns)", () => {
  const rect = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol) => ({ firstRow, firstCol, lastRow, lastCol });

  it("tableMenuAt offers what Excel offers for the selection", () => {
    expect(tableMenuAt(TABLES, rect(3, 2, 4, 3))).toEqual({
      table: "Sales",
      insertRowsAbove: true,
      insertRowsBelow: true,
      deleteRows: true,
      insertColumnsLeft: true,
      insertColumnsRight: true,
      deleteColumns: true,
      rows: 2,
      cols: 2,
    });
    // The header row: no row inserts or deletes.
    expect(tableMenuAt(TABLES, rect(1, 2))).toMatchObject({ insertRowsAbove: false, insertRowsBelow: false, deleteRows: false, rows: 1 });
    // The totals row: insert above only.
    expect(tableMenuAt(TABLES, rect(7, 5))).toMatchObject({ table: "Costs", insertRowsAbove: true, insertRowsBelow: false, deleteRows: false });
    // Every column: no column delete.
    expect(tableMenuAt(TABLES, rect(3, 1, 3, 3))).toMatchObject({ deleteColumns: false, cols: 3 });
    // Leaving the table, or outside.
    expect(tableMenuAt(TABLES, rect(3, 3, 3, 4))).toBeNull();
    expect(tableMenuAt(TABLES, rect(20, 20))).toBeNull();
  });

  it("each action is one write and one undo step", async () => {
    const t = setup();
    expect(t.tables.canEditTableMenu()).toBe(true);
    expect(await t.tables.insertRows("Sales", 3, 2, 2, false)).toBe(true);
    expect(await t.tables.deleteRows("Sales", rect(3, 1, 4, 3))).toBe(true);
    expect(await t.tables.insertColumns("Sales", 3, 2, 1, true)).toBe(true);
    expect(await t.tables.deleteColumns("Sales", rect(3, 2))).toBe(true);
    expect(t.calls).toEqual([
      "insertTableRows S Sales 3,2 2 false @v1",
      "deleteTableRows S Sales 3-4 @v2",
      "insertTableColumns S Sales 3,2 1 true @v3",
      "deleteTableColumns S Sales 2-2 false @v4",
    ]);
    expect(t.history.state().undoStack).toHaveLength(4);
    await t.history.undo();
    expect(t.calls[4]).toMatch(/^revert r5 @/);
  });

  it("without the transport calls the menu does nothing", async () => {
    const history = createEditHistory({ transport: { writeCells: async () => ({}) as never, revertOwnerEdit: async () => ({}) as never }, fileVersion: () => "v1", sheetName: () => "S", reload: () => {}, notify: () => {} });
    const te = createTableEdit({ transport: { revertOwnerEdit: async () => ({}) as never }, writer: history, sheetName: () => "S", canEdit: () => true, select: () => {} });
    expect(te.canEditTableMenu()).toBe(false);
    expect(te.canFillColumn()).toBe(false);
    expect(await te.insertRows("Sales", 3, 2, 1, false)).toBe(false);
    expect(await te.fillColumn("Sales", 3, 2)).toBe(false);
  });
});

describe("auto-expansion on paste", () => {
  const rect = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol) => ({ firstRow, firstCol, lastRow, lastCol });

  it("tableExpandForBlock: a block starting below or right of a table, overlapping none", () => {
    expect(tableExpandForBlock(TABLES, rect(6, 1, 8, 3))).toBe("Sales");
    expect(tableExpandForBlock(TABLES, rect(2, 4, 3, 4))).toBe("Sales");
    // Reaching into Costs (F2:G8), below a totals row, inside, far away.
    expect(tableExpandForBlock(TABLES, rect(2, 4, 3, 5))).toBeNull();
    expect(tableExpandForBlock(TABLES, rect(8, 5, 9, 6))).toBeNull();
    expect(tableExpandForBlock(TABLES, rect(3, 2, 4, 2))).toBeNull();
    expect(tableExpandForBlock(TABLES, rect(20, 20))).toBeNull();
  });

  it("expandBlock writes the range as one undo step, silently refused", async () => {
    const calls: string[] = [];
    let n = 1;
    const notices: string[] = [];
    const transport = {
      writeCells: async () => ({}) as never,
      async revertOwnerEdit() {
        return { fileVersion: `v${++n}`, revisionId: `r${n}` };
      },
      async expandTableRange(sheet: string, table: string, r: { firstRow: number; lastRow: number; firstCol: number; lastCol: number }, base: string) {
        calls.push(`expandTableRange ${sheet} ${table} ${r.firstRow},${r.firstCol}:${r.lastRow},${r.lastCol} @${base}`);
        if (table === "No") throw { kind: "invalid", message: "empty" };
        return { fileVersion: `v${++n}`, revisionId: `r${n}`, recalculated: 0 };
      },
    };
    const history = createEditHistory({ transport, fileVersion: () => "v1", sheetName: () => "S", reload: () => {}, notify: (k: string) => notices.push(k) });
    const te = createTableEdit({ transport, writer: history, sheetName: () => "S", canEdit: () => true, select: () => {} });
    expect(await te.expandBlock("Sales", rect(6, 1, 8, 3))).toBe(true);
    expect(calls).toEqual(["expandTableRange S Sales 6,1:8,3 @v1"]);
    expect(history.state().undoStack).toHaveLength(1);
    expect(await te.expandBlock("No", rect(6, 1))).toBe(false);
    expect(notices).toEqual([]);
  });
});

describe("table style options", () => {
  it("setOptions writes the options as one undo step; busy shows the notice", async () => {
    const calls: string[] = [];
    let n = 1;
    const notices: string[] = [];
    let editable = true;
    const transport = {
      writeCells: async () => ({}) as never,
      async revertOwnerEdit(id: string, base: string) {
        calls.push(`revert ${id} @${base}`);
        return { fileVersion: `v${++n}`, revisionId: `r${n}` };
      },
      async setTableOptions(sheet: string, table: string, o: Record<string, boolean | undefined>, base: string) {
        calls.push(`setTableOptions ${sheet} ${table} ${JSON.stringify(o)} @${base}`);
        return { fileVersion: `v${++n}`, revisionId: `r${n}`, recalculated: 1 };
      },
    };
    const history = createEditHistory({ transport, fileVersion: () => "v1", sheetName: () => "S", reload: () => {}, notify: () => {} });
    const te = createTableEdit({ transport, writer: history, sheetName: () => "S", canEdit: () => editable, select: () => {}, notify: (k) => notices.push(k) });
    expect(te.canSetOptions()).toBe(true);
    expect(await te.setOptions("Sales", { totalsRow: true, bandedRows: false })).toBe(true);
    expect(calls).toEqual(['setTableOptions S Sales {"totalsRow":true,"bandedRows":false} @v1']);
    expect(history.state().undoStack).toHaveLength(1);
    await history.undo();
    expect(calls[1]).toMatch(/^revert r2 @/);
    editable = false;
    expect(await te.setOptions("Sales", { totalsRow: false })).toBe(false);
    expect(notices).toEqual(["canvas_edit_busy_notice"]);
  });

  it("without the transport call there is nothing to set", async () => {
    const history = createEditHistory({ transport: { writeCells: async () => ({}) as never, revertOwnerEdit: async () => ({}) as never }, fileVersion: () => "v1", sheetName: () => "S", reload: () => {}, notify: () => {} });
    const te = createTableEdit({ transport: { revertOwnerEdit: async () => ({}) as never }, writer: history, sheetName: () => "S", canEdit: () => true, select: () => {} });
    expect(te.canSetOptions()).toBe(false);
    expect(await te.setOptions("Sales", { totalsRow: true })).toBe(false);
  });

  it("create makes a table of the selection as one undo step", async () => {
    const calls: string[] = [];
    let n = 1;
    const transport = {
      writeCells: async () => ({}) as never,
      async revertOwnerEdit(id: string, base: string) {
        calls.push(`revert ${id} @${base}`);
        return { fileVersion: `v${++n}`, revisionId: `r${n}` };
      },
      async createTable(sheet: string, range: { firstRow: number; lastCol: number }, hasHeaders: boolean, base: string) {
        calls.push(`createTable ${sheet} ${range.firstRow}..${range.lastCol} ${hasHeaders} @${base}`);
        return { fileVersion: `v${++n}`, revisionId: `r${n}`, recalculated: 0 };
      },
    };
    const history = createEditHistory({ transport, fileVersion: () => "v1", sheetName: () => "S", reload: () => {}, notify: () => {} });
    const te = createTableEdit({ transport, writer: history, sheetName: () => "S", canEdit: () => true, select: () => {} });
    expect(te.canCreate()).toBe(true);
    expect(await te.create({ firstRow: 0, firstCol: 0, lastRow: 3, lastCol: 2 }, false)).toBe(true);
    expect(calls).toEqual(["createTable S 0..2 false @v1"]);
    expect(history.state().undoStack).toHaveLength(1);
    await history.undo();
    expect(calls[1]).toMatch(/^revert r2 @/);
  });

  it("convertToRange sends the table as one undo step", async () => {
    const calls: string[] = [];
    let n = 1;
    const transport = {
      writeCells: async () => ({}) as never,
      async revertOwnerEdit(id: string, base: string) {
        calls.push(`revert ${id} @${base}`);
        return { fileVersion: `v${++n}`, revisionId: `r${n}` };
      },
      async convertTableToRange(sheet: string, table: string, base: string) {
        calls.push(`convertTableToRange ${sheet} ${table} @${base}`);
        return { fileVersion: `v${++n}`, revisionId: `r${n}`, recalculated: 0 };
      },
    };
    const history = createEditHistory({ transport, fileVersion: () => "v1", sheetName: () => "S", reload: () => {}, notify: () => {} });
    const te = createTableEdit({ transport, writer: history, sheetName: () => "S", canEdit: () => true, select: () => {} });
    expect(te.canConvertToRange()).toBe(true);
    expect(te.canCreate()).toBe(false);
    expect(await te.convertToRange("Sales")).toBe(true);
    expect(calls).toEqual(["convertTableToRange S Sales @v1"]);
    expect(history.state().undoStack).toHaveLength(1);
  });

  it("resize sends the new range as one undo step", async () => {
    const calls: string[] = [];
    let n = 1;
    const transport = {
      writeCells: async () => ({}) as never,
      revertOwnerEdit: async () => ({ fileVersion: `v${++n}`, revisionId: `r${n}` }),
      async resizeTable(sheet: string, table: string, r: { firstRow: number; lastRow: number; lastCol: number }, base: string) {
        calls.push(`resizeTable ${sheet} ${table} ${r.firstRow}:${r.lastRow}x${r.lastCol} @${base}`);
        return { fileVersion: `v${++n}`, revisionId: `r${n}`, recalculated: 0 };
      },
    };
    const history = createEditHistory({ transport, fileVersion: () => "v1", sheetName: () => "S", reload: () => {}, notify: () => {} });
    const te = createTableEdit({ transport, writer: history, sheetName: () => "S", canEdit: () => true, select: () => {} });
    expect(te.canResize()).toBe(true);
    expect(await te.resize("Sales", { firstRow: 0, firstCol: 0, lastRow: 9, lastCol: 3 })).toBe(true);
    expect(calls).toEqual(["resizeTable S Sales 0:9x3 @v1"]);
    expect(history.state().undoStack).toHaveLength(1);
  });
});
