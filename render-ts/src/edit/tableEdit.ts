/**
 * Part of amba-office-render (the source of this module).
 *
 * Excel tables that grow as the user types, headless: Tab on the last cell of a table (its
 * bottom-right data cell, not while editing, or Tab committing an edit there) adds a table
 * row and moves to its first cell (`tableRowAtTab`, `createTableEdit().addRow`, the transport's
 * `addTableRow`). Enter on the last row does not add a row (Excel).
 *
 * A value typed in the row just below a table (in its columns; not with a totals row) or in the
 * column just right of it (in its rows) grows the table by that row or column, Excel's
 * AutoCorrect "Include new rows and columns in table" (`tableExpandAt`,
 * `createTableEdit().expand`, the transport's `expandTable`), its own undo step after the
 * typed value's, as Excel's "Undo Table AutoExpansion".
 *
 * A formula typed into a table data cell fills the table column with it when the column's other
 * cells are empty, and the column becomes a calculated column (`tableColumnFillAt`,
 * `createTableEdit().fillColumn`, the transport's `fillTableColumn`), its own undo step after
 * the typed formula's (Excel's "Undo Calculated Column"); a column holding values is left alone
 * (the refusal is silent). A different formula in a calculated column's cell stays an exception.
 *
 * A block pasted there grows the table by all its rows or columns (`tableExpandForBlock`,
 * `createTableEdit().expandBlock`, the transport's `expandTableRange`; the paste flow's
 * `tableExpandFor` option), its own undo step after the paste's.
 *
 * The table menu (Insert Table Rows Above / Below, Insert Table Columns Left / Right, Delete
 * Table Rows / Columns) changes the table only (`tableMenuAt`, `createTableEdit().insertRows`,
 * `deleteRows`, `insertColumns`, `deleteColumns`).
 *
 * Table Style Options (totals row, banded rows / columns, first / last column) write through
 * `createTableEdit().setOptions` (the transport's `setTableOptions`); the layout's
 * `SheetTable.totalsRows` and `styleOptions` give their current state.
 *
 * The tables come from the layout (`SheetLayoutJson.tables`). One undo step per write: undo
 * reverts the write's revision, redo writes it again.
 */
import type { CellRect } from "../grid/geometry.js";
import type { EditTransport, TableStyleOptions } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";

/** A table as the table edits read it (a `SheetTable` of the layout fits). */
export interface EditTable {
  name: string;
  range: CellRect;
  headerRows: number;
  totalsRows: number;
}

const inside = (r: CellRect, row: number, col: number) => row >= r.firstRow && row <= r.lastRow && col >= r.firstCol && col <= r.lastCol;

/** The table holding (row, col), if any. */
export function tableAt<T extends EditTable>(tables: readonly T[] | null | undefined, row: number, col: number): T | null {
  return tables?.find((t) => inside(t.range, row, col)) ?? null;
}

/** The last data row of `t` (above its totals row); -1 when it has no data rows. */
export function tableLastDataRow(t: EditTable): number {
  const last = t.range.lastRow - Math.max(0, t.totalsRows);
  return last >= t.range.firstRow + Math.max(0, t.headerRows) ? last : -1;
}

/** Where Tab from `cell` adds a table row (Excel): `cell` is the bottom-right data cell of a
 * table; then the table and the new row's first cell. Null anywhere else. */
export function tableRowAtTab(tables: readonly EditTable[] | null | undefined, cell: { row: number; col: number }): { table: string; row: number; col: number } | null {
  const t = tableAt(tables, cell.row, cell.col);
  if (!t || cell.col !== t.range.lastCol || cell.row !== tableLastDataRow(t)) return null;
  return { table: t.name, row: cell.row + 1, col: t.range.firstCol };
}

/** The table a value typed at (row, col) grows (Excel's auto-expansion): the cell is in the row
 * just below a table (in its columns, the table without a totals row) or in the column just right
 * of it (in its rows, header and totals included), and in no table. Null anywhere else. */
export function tableExpandAt(tables: readonly EditTable[] | null | undefined, row: number, col: number): string | null {
  if (!tables?.length || tableAt(tables, row, col)) return null;
  for (const t of tables) {
    const r = t.range;
    if (row === r.lastRow + 1 && col >= r.firstCol && col <= r.lastCol && t.totalsRows <= 0) return t.name;
    if (col === r.lastCol + 1 && row >= r.firstRow && row <= r.lastRow) return t.name;
  }
  return null;
}

/** The table a block pasted at `rect` grows (Excel's auto-expansion on paste): its top-left cell
 * is where a typed value would grow a table (`tableExpandAt`) and the block overlaps no table.
 * Null anywhere else. */
export function tableExpandForBlock(tables: readonly EditTable[] | null | undefined, rect: CellRect): string | null {
  const name = tableExpandAt(tables, rect.firstRow, rect.firstCol);
  if (!name || !tables) return null;
  const overlaps = tables.some((t) => rect.firstRow <= t.range.lastRow && rect.lastRow >= t.range.firstRow && rect.firstCol <= t.range.lastCol && rect.lastCol >= t.range.firstCol);
  return overlaps ? null : name;
}

/** The table a formula typed at (row, col) may fill a column of: (row, col) is a data cell of a
 * table (not its header or totals row). Null anywhere else. */
export function tableColumnFillAt(tables: readonly EditTable[] | null | undefined, row: number, col: number): string | null {
  const t = tableAt(tables, row, col);
  if (!t || row < t.range.firstRow + Math.max(0, t.headerRows) || row > tableLastDataRow(t)) return null;
  return t.name;
}

/** What the table menu offers for a selection inside one table. */
export interface TableMenu {
  table: string;
  /** Insert Table Rows Above (also on the totals row). */
  insertRowsAbove: boolean;
  /** Insert Table Rows Below (a data row). */
  insertRowsBelow: boolean;
  /** Delete Table Rows (the selection covers a data row). */
  deleteRows: boolean;
  insertColumnsLeft: boolean;
  insertColumnsRight: boolean;
  /** Delete Table Columns (not every column of the table). */
  deleteColumns: boolean;
  /** Rows and columns the selection spans inside the table: the count an insert adds. */
  rows: number;
  cols: number;
}

/** The table menu for `sel` (Excel offers it when the selection lies in one table); null outside. */
export function tableMenuAt(tables: readonly EditTable[] | null | undefined, sel: CellRect): TableMenu | null {
  const t = tableAt(tables, sel.firstRow, sel.firstCol);
  if (!t || !inside(t.range, sel.lastRow, sel.lastCol)) return null;
  const first = t.range.firstRow + Math.max(0, t.headerRows);
  const last = tableLastDataRow(t);
  const dataRow = (r: number) => r >= first && last >= 0 && r <= last;
  const coversData = last >= first && sel.lastRow >= first && sel.firstRow <= last;
  const allCols = sel.firstCol <= t.range.firstCol && sel.lastCol >= t.range.lastCol;
  return {
    table: t.name,
    insertRowsAbove: sel.firstRow >= first,
    insertRowsBelow: dataRow(sel.lastRow),
    deleteRows: coversData,
    insertColumnsLeft: true,
    insertColumnsRight: true,
    deleteColumns: !allCols,
    rows: Math.max(1, Math.min(sel.lastRow, Math.max(last, first)) - Math.max(sel.firstRow, first) + 1),
    cols: sel.lastCol - sel.firstCol + 1,
  };
}

/** The notices the table edits report (a refused write is the writer's). */
export type TableEditNoticeKey = "canvas_edit_busy_notice";

export interface TableEditOptions {
  transport: Pick<EditTransport, "addTableRow" | "expandTable" | "revertOwnerEdit"> &
    Partial<Pick<EditTransport, "expandTableRange" | "fillTableColumn" | "insertTableRows" | "deleteTableRows" | "insertTableColumns" | "deleteTableColumns" | "setTableOptions" | "createTable" | "convertTableToRange" | "resizeTable">>;
  writer: EditWriter;
  /** The sheet shown. */
  sheetName: () => string | undefined;
  /** Whether a write may run now (editable, not read-only, no write saving). */
  canEdit: () => boolean;
  /** Selects a cell (and reveals it). */
  select: (row: number, col: number) => void;
  notify?: (key: TableEditNoticeKey) => void;
}

export interface TableEdit {
  /** Whether the transport can add table rows. */
  canAddRow(): boolean;
  /** Adds a row to `table` and selects (row, col), the new row's first cell; true when written. */
  addRow(table: string, row: number, col: number): Promise<boolean>;
  /** Whether the transport can grow tables by a typed value. */
  canExpand(): boolean;
  /** Grows `table` by the value typed at (row, col) (`tableExpandAt`); the selection stays. */
  expand(table: string, row: number, col: number): Promise<boolean>;
  /** Grows `table` by the block pasted at `rect` (`tableExpandForBlock`): its own undo step, no
   * notice when refused (a paste that does not grow the table stays a plain paste). */
  expandBlock(table: string, rect: CellRect): Promise<boolean>;
  /** Whether the transport can fill calculated columns. */
  canFillColumn(): boolean;
  /** Fills the column of `table` with the formula typed at (row, col) (`tableColumnFillAt`);
   * false, with no notice, when the column holds values. */
  fillColumn(table: string, row: number, col: number): Promise<boolean>;
  /** Whether the transport has the table menu's edits. */
  canEditTableMenu(): boolean;
  /** Inserts `count` table rows above (or `below`) the row of (row, col). */
  insertRows(table: string, row: number, col: number, count: number, below: boolean): Promise<boolean>;
  /** Deletes the table's data rows that `range` covers. */
  deleteRows(table: string, range: CellRect): Promise<boolean>;
  /** Inserts `count` table columns left (or `right`) of the column of (row, col). */
  insertColumns(table: string, row: number, col: number, count: number, right: boolean): Promise<boolean>;
  /** Deletes the table columns `range` covers; formulas naming them become `#REF!` only with `allowRefErrors`. */
  deleteColumns(table: string, range: CellRect, allowRefErrors?: boolean): Promise<boolean>;
  /** Whether the transport can change Table Style Options. */
  canSetOptions(): boolean;
  /** Changes the Table Style Options of `table` (one undo step; busy shows the notice). */
  setOptions(table: string, options: TableStyleOptions): Promise<boolean>;
  /** Whether the transport can create tables (Ctrl+T). */
  canCreate(): boolean;
  /** Makes `range` a table (Ctrl+T; "My table has headers" is `hasHeaders`, default on): one undo step. */
  create(range: CellRect, hasHeaders?: boolean): Promise<boolean>;
  /** Whether the transport can convert tables to ranges. */
  canConvertToRange(): boolean;
  /** Excel's Convert to Range on `table`: one undo step. */
  convertToRange(table: string): Promise<boolean>;
  /** Whether the transport can resize tables. */
  canResize(): boolean;
  /** Excel's Resize Table: `table` becomes `range` (same header row): one undo step. */
  resize(table: string, range: CellRect): Promise<boolean>;
}

export function createTableEdit(o: TableEditOptions): TableEdit {
  /** One write and its undo step (undo reverts the revision, redo sends again). */
  async function write(sheet: string, send: () => Promise<{ fileVersion: string; revisionId: string | null } | null>): Promise<boolean> {
    const res = await send();
    if (!res) return false;
    let revision = res.revisionId;
    if (revision) {
      o.writer.record({
        sheet,
        cells: [],
        replay: async (side) => {
          if (side === "before") {
            const id = revision;
            return !!(id && (await o.writer.send((base) => o.transport.revertOwnerEdit(id, base))));
          }
          const r = await send();
          if (r) revision = r.revisionId;
          return !!r;
        },
      });
    }
    return true;
  }

  return {
    canAddRow: () => !!o.transport.addTableRow,
    async addRow(table, row, col) {
      const sheet = o.sheetName();
      const call = o.transport.addTableRow;
      if (!sheet || !call) return false;
      if (!o.canEdit()) {
        o.notify?.("canvas_edit_busy_notice");
        return false;
      }
      const ok = await write(sheet, () => o.writer.send((base) => call(sheet, table, base)));
      if (ok) o.select(row, col);
      return ok;
    },
    canExpand: () => !!o.transport.expandTable,
    async expand(table, row, col) {
      const sheet = o.sheetName();
      const call = o.transport.expandTable;
      if (!sheet || !call || !o.canEdit()) return false;
      return write(sheet, () => o.writer.send((base) => call(sheet, table, row, col, base)));
    },
    async expandBlock(table, rect) {
      const sheet = o.sheetName();
      const call = o.transport.expandTableRange;
      if (!sheet || !call || !o.canEdit()) return false;
      const range = { firstRow: rect.firstRow, lastRow: rect.lastRow, firstCol: rect.firstCol, lastCol: rect.lastCol };
      return write(sheet, () => o.writer.send((base) => call(sheet, table, range, base), undefined, () => true));
    },
    canFillColumn: () => !!o.transport.fillTableColumn,
    async fillColumn(table, row, col) {
      const sheet = o.sheetName();
      const call = o.transport.fillTableColumn;
      if (!sheet || !call || !o.canEdit()) return false;
      // A column holding values is not filled (Excel only offers to overwrite it): no notice.
      return write(sheet, () => o.writer.send((base) => call(sheet, table, row, col, false, base), undefined, () => true));
    },
    canEditTableMenu: () => !!(o.transport.insertTableRows && o.transport.deleteTableRows && o.transport.insertTableColumns && o.transport.deleteTableColumns),
    insertRows: (table, row, col, count, below) => {
      const call = o.transport.insertTableRows;
      return menu(!!call, (sheet, base) => call!(sheet, table, row, col, count, below, base));
    },
    deleteRows: (table, range) => {
      const call = o.transport.deleteTableRows;
      return menu(!!call, (sheet, base) => call!(sheet, table, range, base));
    },
    insertColumns: (table, row, col, count, right) => {
      const call = o.transport.insertTableColumns;
      return menu(!!call, (sheet, base) => call!(sheet, table, row, col, count, right, base));
    },
    deleteColumns: (table, range, allowRefErrors = false) => {
      const call = o.transport.deleteTableColumns;
      return menu(!!call, (sheet, base) => call!(sheet, table, range, allowRefErrors, base));
    },
    canSetOptions: () => !!o.transport.setTableOptions,
    setOptions: (table, options) => {
      const call = o.transport.setTableOptions;
      return menu(!!call, (sheet, base) => call!(sheet, table, { ...options }, base));
    },
    canCreate: () => !!o.transport.createTable,
    create: (range, hasHeaders = true) => {
      const call = o.transport.createTable;
      return menu(!!call, (sheet, base) => call!(sheet, range, hasHeaders, base));
    },
    canConvertToRange: () => !!o.transport.convertTableToRange,
    convertToRange: (table) => {
      const call = o.transport.convertTableToRange;
      return menu(!!call, (sheet, base) => call!(sheet, table, base));
    },
    canResize: () => !!o.transport.resizeTable,
    resize: (table, range) => {
      const call = o.transport.resizeTable;
      return menu(!!call, (sheet, base) => call!(sheet, table, range, base));
    },
  };

  /** A table menu edit: one write and its undo step; busy shows the notice. */
  async function menu(has: boolean, call: (sheet: string, base: string) => Promise<{ fileVersion: string; revisionId: string | null }>): Promise<boolean> {
    const sheet = o.sheetName();
    if (!sheet || !has) return false;
    if (!o.canEdit()) {
      o.notify?.("canvas_edit_busy_notice");
      return false;
    }
    return write(sheet, () => o.writer.send((base) => call(sheet, base)));
  }
}
