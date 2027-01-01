/**
 * Excel tables that grow as the owner types: Tab on a table's last cell adds a table row and
 * selects its first cell (Enter never adds one), and a value typed just below or right of a table
 * grows it, its own undo step after the typed value's, as Excel's "Undo Table AutoExpansion".
 *
 * The rules live in amba-office-render's headless `createTableEdit` (`tableRowAtTab`,
 * `tableExpandAt`); this composable hands it the host's writes, and the grid's keys and the cell
 * editor their runners. Binary .xls / .xlsb have no table writer: there Tab moves as usual and a
 * typed value only writes the cell.
 *
 * A formula typed into a table data cell fills its empty column (Excel's calculated column), a
 * block pasted just below or right of a table grows it, each its own undo step after the write;
 * and the cell menu's table entries (Insert table rows above / below, columns left / right,
 * Delete table rows / columns; `tableMenuAt`), greyed out with the reason on .xls / .xlsb.
 * Deleting columns that formulas name asks first, then writes the `#REF!`s.
 *
 * Table Design: Table Style Options, Insert ▸ Table (Ctrl+T), Convert to Range and Resize Table
 * go through `design`, one undo step each; the host builds their menu, dialogs and key.
 */
import type { ComputedRef } from "vue";
import {
  type WritePlace,
  createTableEdit,
  tableColumnFillAt,
  tableExpandAt,
  tableExpandForBlock,
  tableMenuAt,
  tableRowAtTab,
  type CellRect,
  type EditTable,
  type EditWriter,
  type GridCell,
  type SheetTable,
  type TableEditOptions,
  type TableStyleOptions,
} from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetTableCall, SheetTextKey } from "./sheetEditPorts";
import { fileMark } from "./useSheetStructure";

/** A table of the layout as the table edits read it: Table Design also reads its style options. */
export type SheetGridTable = EditTable & Pick<Partial<SheetTable>, "styleOptions">;

/** One table entry of the cell menu (`canvas_menu_table_*`; the ids are stable). */
export interface TableMenuEntry {
  id: "table-rows-above" | "table-rows-below" | "table-cols-left" | "table-cols-right" | "table-rows-delete" | "table-cols-delete";
  labelKey: SheetTextKey;
  icon: string;
  disabled: boolean;
  /** Why it is off on a binary file (`binary_off_table_menu` with the extension). */
  binary: string | null;
  run: () => unknown;
}

/** A table that took columns by itself, for a value typed or a block pasted beside it. */
export interface GrownTable {
  sheet: string;
  table: string;
  /** The first column it took. */
  col: number;
  lastCol: number;
  /** Its columns before. */
  was: { firstCol: number; lastCol: number };
  /** The header cells that were empty: they now hold the names the columns were given. */
  names: GridCell[];
}

/** What the table edits use of the cell editor (`useSheetEditor`, which builds them). */
export interface TableEditHost {
  send: EditWriter["send"];
  record: EditWriter["record"];
  editable: ComputedRef<boolean>;
  readOnly: ComputedRef<boolean>;
  saving: ComputedRef<boolean>;
  outsideChanges?: () => number;
}

/** Tab and typed-value growth of Excel tables, for the grid's keys and the cell editor. */
export interface SheetTableEdit {
  /** Tab on a table's last cell (the grid's `addTableRow` key action): false when this file
   * cannot add table rows (the grid then moves right as usual). */
  addRow(table: string, row: number, col: number): boolean;
  /** The cell editor's `tableRowAtTab`: Tab committed (row, col). */
  rowAtTab(row: number, col: number): (() => unknown) | null;
  /** The cell editor's `tableExpandAt`: a value was written at (row, col). */
  expandAt(row: number, col: number): (() => unknown) | null;
  /** The cell editor's `tableColumnFillAt`: a formula was written at (row, col). */
  fillAt(row: number, col: number): (() => unknown) | null;
  /** The paste flow's `tableExpandFor`: a block was pasted at `area`. */
  expandFor(area: CellRect): (() => unknown) | null;
  /** The table of a growth, while it is shown and stands; null otherwise. */
  standing(grown: GrownTable): SheetGridTable | null;
  /** Undoes a growth after other edits: the table gives the columns back, their cells stay. */
  takeBack(grown: GrownTable): Promise<boolean>;
  /** The cell menu's table entries for `sel` (empty outside a table); `confirmRef` asks before
   * a column delete writes `#REF!`. */
  menu(sel: CellRect, confirmRef: () => Promise<boolean>): TableMenuEntry[];
  /** Table Design. */
  design: TableDesignWrites;
}

/** The Table Design writes, one undo step each; a refusal shows the refused-write notice. */
export interface TableDesignWrites {
  /** The shown sheet's tables. */
  tables(): readonly SheetGridTable[];
  /** ".xls" / ".xlsb" when the file has no table writer (the items are greyed out), else null. */
  binary(): string | null;
  /** Whether a Table Design write may run now (editable, not read-only, a table writer). */
  canWrite(): boolean;
  setOptions(table: string, options: TableStyleOptions): Promise<boolean>;
  create(range: CellRect, hasHeaders: boolean): Promise<boolean>;
  convertToRange(table: string): Promise<boolean>;
  resize(table: string, range: CellRect): Promise<boolean>;
  /**
   * The writes for a command chosen now that asks first: they go to the file and sheet of this
   * moment, and are refused with the notice when the file is another one or was changed since.
   */
  pin?(): Pick<TableDesignWrites, "setOptions" | "create" | "convertToRange" | "resize">;
}

export function useSheetTableEdit(o: {
  /** The host's writes; the table ones are undefined when the format has no table writer. */
  edit: Pick<SheetEditTransport, "writeCells" | "revertOwnerEdit" | SheetTableCall>;
  file: Pick<SheetFileInfo, "binaryExt"> & Partial<Pick<SheetFileInfo, "key">>;
  editor: TableEditHost;
  sheetName: () => string | undefined;
  /** The shown sheet's Excel tables (the layout's `tables`), read when a key or a commit asks. */
  tables: () => readonly SheetGridTable[] | null | undefined;
  /** Selects a cell and reveals it. */
  select: (row: number, col: number) => void;
  notify: (key: SheetTextKey) => void;
  /** Whether a cell is surely empty (false when it is not read yet). */
  isEmpty?: (row: number, col: number) => boolean;
  onGrown?: (grown: GrownTable) => void;
}): SheetTableEdit {
  /** Set while a table menu write runs: reads an `invalid` refusal first (true: handled). */
  let refusal: ((message: string) => boolean) | null = null;

  const core = createTableEdit({
    // The core reads each table call when it runs: undefined then means "not in this format".
    transport: o.edit as TableEditOptions["transport"],
    writer: {
      send: (call, shown, refused) => o.editor.send(call, shown, refused ?? (refusal ? (m) => !!refusal?.(m) : undefined)),
      record: o.editor.record,
    },
    sheetName: o.sheetName,
    fileMark: fileMark(o.file, o.editor),
    tables: o.tables,
    canEdit: () => o.editor.editable.value && !o.editor.readOnly.value && !o.editor.saving.value,
    select: o.select,
    notify: o.notify,
  });

  /** Whether table rows can be added in this file at all (editable, a table writer). */
  const canAddRow = () => o.editor.editable.value && core.canAddRow();
  const canExpand = () => o.editor.editable.value && core.canExpand();

  function addRow(table: string, row: number, col: number): boolean {
    if (!canAddRow()) return false;
    void core.addRow(table, row, col, core.here());
    return true;
  }

  function rowAtTab(row: number, col: number): (() => unknown) | null {
    const t = canAddRow() ? tableRowAtTab(o.tables(), { row, col }) : null;
    const at = core.here();
    return t ? () => core.addRow(t.table, t.row, t.col, at) : null;
  }

  function expandAt(row: number, col: number): (() => unknown) | null {
    const t = canExpand() ? tableExpandAt(o.tables(), row, col) : null;
    const at = core.here();
    return t ? () => told(t, { firstRow: row, lastRow: row, firstCol: col, lastCol: col }, () => core.expand(t, row, col, at)) : null;
  }

  /** Runs the growth of `table` by what is at `area`, and says so when that is a new column. */
  async function told(table: string, area: CellRect, grow: () => Promise<boolean>): Promise<boolean> {
    const sheet = o.sheetName();
    const was = o.tables()?.find((t) => t.name === table && area.firstCol > t.range.lastCol);
    if (!was || !sheet) return grow();
    const { firstRow, firstCol, lastCol } = was.range;
    const names: GridCell[] = [];
    if (was.headerRows && area.firstRow > firstRow) {
      for (let col = lastCol + 1; col <= area.lastCol; col++) if (o.isEmpty?.(firstRow, col)) names.push({ row: firstRow, col });
    }
    const ok = await grow();
    if (ok) o.onGrown?.({ sheet, table, col: area.firstCol, lastCol: area.lastCol, was: { firstCol, lastCol }, names });
    return ok;
  }

  /** The table of `g` when it is on the sheet shown and still ends at the column it took. */
  const standing = (g: GrownTable) => (o.sheetName() === g.sheet ? (o.tables()?.find((t) => t.name === g.table && t.range.firstCol === g.was.firstCol && t.range.lastCol === g.lastCol) ?? null) : null);

  /** Takes the columns of `g` out of its table again; what was typed or pasted there stays. */
  async function takeBack(g: GrownTable): Promise<boolean> {
    const t = standing(g);
    return !!t && core.takeBack(g.table, { ...rect(t.range), lastCol: g.was.lastCol }, g.names, core.here());
  }

  function fillAt(row: number, col: number): (() => unknown) | null {
    const t = o.editor.editable.value && core.canFillColumn() ? tableColumnFillAt(o.tables(), row, col) : null;
    const at = core.here();
    return t ? () => core.fillColumn(t, row, col, at) : null;
  }

  function expandFor(area: CellRect): (() => unknown) | null {
    const t = canExpand() ? tableExpandForBlock(o.tables(), area) : null;
    const at = core.here();
    return t ? () => told(t, area, () => core.expandBlock(t, area, at)) : null;
  }

  /** Delete table columns; a refusal naming `#REF!` asks, then deletes with the `#REF!`s. */
  async function deleteColumns(table: string, sel: CellRect, confirmRef: () => Promise<boolean>, at: WritePlace): Promise<boolean> {
    let ref = false;
    refusal = (m) => (ref = /#REF!/.test(m));
    try {
      if (await core.deleteColumns(table, sel, false, at)) return true;
    } finally {
      refusal = null;
    }
    return ref && (await confirmRef()) ? core.deleteColumns(table, sel, true, at) : false;
  }

  function menu(sel: CellRect, confirmRef: () => Promise<boolean>): TableMenuEntry[] {
    const m = tableMenuAt(o.tables(), sel);
    if (!m) return [];
    // The entries are about this sheet's table, however long the menu stays open.
    const at = core.here();
    const ext = o.file.binaryExt();
    const off = !ext && !(o.editor.editable.value && !o.editor.readOnly.value && core.canEditTableMenu());
    const r = { firstRow: sel.firstRow, lastRow: sel.lastRow, firstCol: sel.firstCol, lastCol: sel.lastCol };
    const entry = (id: TableMenuEntry["id"], labelKey: SheetTextKey, icon: string, on: boolean, run: () => unknown): TableMenuEntry[] =>
      on ? [{ id, labelKey, icon, disabled: !!ext || off, binary: ext, run: () => (ext || off ? undefined : run()) }] : [];
    return [
      ...entry("table-rows-above", "canvas_menu_table_rows_above", "mdi:table-row-plus-before", m.insertRowsAbove, () => core.insertRows(m.table, sel.firstRow, sel.firstCol, m.rows, false, at)),
      ...entry("table-rows-below", "canvas_menu_table_rows_below", "mdi:table-row-plus-after", m.insertRowsBelow, () => core.insertRows(m.table, sel.lastRow, sel.firstCol, m.rows, true, at)),
      ...entry("table-cols-left", "canvas_menu_table_cols_left", "mdi:table-column-plus-before", m.insertColumnsLeft, () => core.insertColumns(m.table, sel.firstRow, sel.firstCol, m.cols, false, at)),
      ...entry("table-cols-right", "canvas_menu_table_cols_right", "mdi:table-column-plus-after", m.insertColumnsRight, () => core.insertColumns(m.table, sel.firstRow, sel.lastCol, m.cols, true, at)),
      ...entry("table-rows-delete", "canvas_menu_table_rows_delete", "mdi:table-row-remove", m.deleteRows, () => core.deleteRows(m.table, r, at)),
      ...entry("table-cols-delete", "canvas_menu_table_cols_delete", "mdi:table-column-remove", m.deleteColumns, () => deleteColumns(m.table, r, confirmRef, at)),
    ];
  }

  const rect = (r: CellRect): CellRect => ({ firstRow: r.firstRow, lastRow: r.lastRow, firstCol: r.firstCol, lastCol: r.lastCol });
  const design: TableDesignWrites = {
    tables: () => o.tables() ?? [],
    binary: () => o.file.binaryExt(),
    canWrite: () => o.editor.editable.value && !o.editor.readOnly.value && core.canSetOptions() && core.canCreate() && core.canConvertToRange() && core.canResize(),
    setOptions: (table, options) => core.setOptions(table, options),
    create: (range, hasHeaders) => core.create(rect(range), hasHeaders),
    convertToRange: (table) => core.convertToRange(table),
    resize: (table, range) => core.resize(table, rect(range)),
    pin: () => {
      const at = core.here();
      return {
        setOptions: (table, options) => core.setOptions(table, options, at),
        create: (range, hasHeaders) => core.create(rect(range), hasHeaders, at),
        convertToRange: (table) => core.convertToRange(table, at),
        resize: (table, range) => core.resize(table, rect(range), at),
      };
    },
  };

  return { addRow, rowAtTab, expandAt, fillAt, expandFor, standing, takeBack, menu, design };
}
