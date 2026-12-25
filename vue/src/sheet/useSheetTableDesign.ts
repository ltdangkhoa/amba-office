/**
 * Table Design on the canvas grid, over the editor's table writes (`editor.tables.design`):
 *
 * - inside a table the cell menu has a "Table design" submenu: check boxes for Header row, Totals
 *   row, Banded rows, Banded columns, First column and Last column (state from the layout's
 *   `headerRows`, `totalsRows` and `styleOptions`; each toggle one write), then "Resize table…" (a
 *   range prompt prefilled with the table's range) and "Convert to range…" (after a question);
 * - outside a table, Insert ▸ "Table…" and ⌘T / Ctrl+T open the Create table prompt: the range (a
 *   single cell takes the block around it) and "My table has headers", on when the first row is all
 *   text.
 *
 * Every write is one undo step; a refusal of the host (overlap, merged cells, a pivot table, a
 * header row moved by a resize) shows the refused-write notice. On .xls / .xlsb the entries are
 * greyed out with the reason; a file without sheets (CSV, TSV) has none. A host without the table
 * writes gives no `design`, and has none either.
 *
 * The questions go through `ask` (`SheetQuestions`); without one the package's own dialogs ask.
 * `sheetTableItems` builds the cell menu's other table entries (insert and delete rows and columns).
 */
import { getCurrentInstance } from "vue";
import { isWholeSheet, numbersOf, rangeA1, readTyped, rectOf, tableAt, type CellRect, type GridCell, type TableStyleOptions, type OfficeLocale } from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetMenuItem, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { sheetQuestions, type SheetQuestions } from "./sheetQuestions";
import type { SheetGridTable, SheetTableEdit, TableDesignWrites } from "./useSheetTableEdit";

type PinnedWrites = Pick<TableDesignWrites, "setOptions" | "create" | "convertToRange" | "resize">;
type SheetText = (key: SheetTextKey, params?: SheetTextParams) => string;

/**
 * The typed range of a table prompt (`A1:C5`, `=$A$1:$C$5`, `Sheet!A1:C5`), null when it is none, or
 * when it names another sheet than `sheet`: a table is made on the sheet it was asked for.
 */
export function typedRange(text: string, sheet?: string): CellRect | null {
  const s = text.trim().replace(/^=/, "");
  const bang = s.lastIndexOf("!");
  const named = s.slice(0, Math.max(bang, 0)).trim().replace(/^'(.*)'$/, "$1").replace(/''/g, "'");
  if (bang >= 0 && sheet !== undefined && named.toLowerCase() !== sheet.toLowerCase()) return null;
  return rectOf((bang >= 0 ? s.slice(bang + 1) : s).replace(/\s+/g, ""));
}

/** Whether every cell of a first row shows text (the default of "My table has headers"); `locale`: the signs of its numbers. */
export function firstRowIsText(cells: readonly string[] | undefined, locale?: OfficeLocale): boolean {
  const isNumber = (c: string) => Number.isFinite(Number(c.replace(/[\s,]/g, ""))) || readTyped(c, numbersOf(locale)) !== null;
  return !!cells?.length && cells.every((c) => c.trim() !== "" && !isNumber(c));
}

/** One Table Style Options check box: its id, label, tip, current state and the option it flips. */
const OPTIONS: Array<{ id: string; label: SheetTextKey; tip: SheetTextKey; on: (t: SheetGridTable) => boolean; set: (on: boolean) => TableStyleOptions }> = [
  { id: "table-opt-header", label: "canvas_table_header_row", tip: "canvas_table_header_row_tip", on: (t) => t.headerRows > 0, set: (on) => ({ headerRow: on }) },
  { id: "table-opt-totals", label: "canvas_table_totals_row", tip: "canvas_table_totals_row_tip", on: (t) => t.totalsRows > 0, set: (on) => ({ totalsRow: on }) },
  { id: "table-opt-banded-rows", label: "canvas_table_banded_rows", tip: "canvas_table_banded_rows_tip", on: (t) => !!t.styleOptions?.bandedRows, set: (on) => ({ bandedRows: on }) },
  { id: "table-opt-banded-cols", label: "canvas_table_banded_cols", tip: "canvas_table_banded_cols_tip", on: (t) => !!t.styleOptions?.bandedColumns, set: (on) => ({ bandedColumns: on }) },
  { id: "table-opt-first-col", label: "canvas_table_first_col", tip: "canvas_table_first_col_tip", on: (t) => !!t.styleOptions?.firstColumn, set: (on) => ({ firstColumn: on }) },
  { id: "table-opt-last-col", label: "canvas_table_last_col", tip: "canvas_table_last_col_tip", on: (t) => !!t.styleOptions?.lastColumn, set: (on) => ({ lastColumn: on }) },
];

export interface SheetTableDesignOptions {
  /** The editor's Table Design writes; undefined when the host has none. */
  design: () => TableDesignWrites | undefined;
  /** `planSort` finds the block around a single cell; without it the prompt starts with the selection. */
  edit: Pick<SheetEditTransport, "planSort">;
  file: Pick<SheetFileInfo, "has" | "sheetless">;
  /** The host's dialogs; absent: the package's. */
  ask?: SheetQuestions;
  sheetName: () => string | undefined;
  locale: () => OfficeLocale;
  selection: () => CellRect;
  active: () => GridCell;
  text: SheetText;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
}

export function useSheetTableDesign(o: SheetTableDesignOptions) {
  const ask = o.ask ?? sheetQuestions(getCurrentInstance()?.appContext);
  /** The Table Design entries for this file: none on a file without sheets. */
  const writes = () => (o.file.sheetless() ? undefined : o.design());
  const tableHere = (d: TableDesignWrites) => tableAt(d.tables(), o.active().row, o.active().col);

  /** Disabled state and tip of a Table Design entry: off on a binary file (with the reason) or read-only. */
  function state(d: TableDesignWrites, tip?: string): Pick<SheetMenuItem, "disabled" | "hint"> {
    const ext = d.binary();
    if (ext) return { disabled: true, hint: o.text("binary_off_table_design", { ext }) };
    return { disabled: !d.canWrite(), ...(tip ? { hint: tip } : {}) };
  }

  /** The writes of a command that asks first: they go where it was chosen, whatever is shown when the answer comes. */
  const pinned = (d: TableDesignWrites): PinnedWrites => d.pin?.() ?? d;

  /** The range a prompt gives back, or null (Cancel, or a refused text with its notice). */
  function parsed(value: string | null | undefined, sheet: string | undefined): CellRect | null {
    if (value == null) return null;
    const r = typedRange(value, sheet);
    if (!r) o.notify("canvas_table_range_invalid", { range: value.trim() }, true);
    return r;
  }

  /** Insert ▸ Table / ⌘T: the Create table prompt over the selection, then the write. */
  async function openCreate(): Promise<boolean> {
    const d = writes();
    const sheet = o.sheetName();
    if (!d || !sheet || !d.canWrite()) return false;
    const sel = o.selection();
    if (isWholeSheet(sel)) return false;
    const a = o.active();
    const at = pinned(d);
    const single = sel.firstRow === sel.lastRow && sel.firstCol === sel.lastCol;
    const plan = o.file.has() && o.edit.planSort ? await o.edit.planSort(sheet, sel, a.row, a.col, o.locale()).catch(() => null) : null;
    const range = single && plan ? plan.range : sel;
    const samePlan = !!plan && plan.range.firstRow === range.firstRow && plan.range.firstCol === range.firstCol && plan.range.lastCol === range.lastCol;
    const headers = samePlan ? firstRowIsText(plan?.headers, o.locale()) : (plan?.header ?? true);
    const answer = await ask.promptCheck({
      title: o.text("canvas_table_create"),
      inputLabel: o.text("canvas_table_range_label"),
      defaultValue: rangeA1(range),
      checkLabel: o.text("canvas_table_has_headers"),
      checked: headers,
      confirmLabel: o.text("canvas_table_create"),
      cancelLabel: o.text("btn_cancel"),
    });
    const r = parsed(answer?.value, sheet);
    return !!(answer && r) && at.create(r, answer.checked);
  }

  /** Resize table: a range prompt prefilled with the table's range. */
  async function openResize(at: PinnedWrites, table: SheetGridTable): Promise<boolean> {
    const sheet = o.sheetName();
    const value = await ask.prompt({
      title: o.text("canvas_table_resize"),
      message: o.text("canvas_table_resize_hint"),
      inputLabel: o.text("canvas_table_range_label"),
      defaultValue: rangeA1(table.range),
      confirmLabel: o.text("canvas_table_resize"),
      cancelLabel: o.text("btn_cancel"),
    });
    const r = parsed(value, sheet);
    return !!r && at.resize(table.name, r);
  }

  /** Convert to range, after its question. */
  async function convert(at: PinnedWrites, table: SheetGridTable): Promise<boolean> {
    const label = o.text("canvas_table_convert_range");
    const yes = await ask.confirm({ title: label, message: o.text("canvas_table_convert_confirm"), confirmLabel: label, cancelLabel: o.text("btn_cancel") });
    return yes && at.convertToRange(table.name);
  }

  /** The cell menu's Table design submenu (inside a table) or Insert ▸ Table… (outside one). */
  function menuItems(): SheetMenuItem[] {
    const d = writes();
    if (!d) return [];
    const table = tableHere(d);
    if (!table) {
      const s = isWholeSheet(o.selection()) ? { disabled: true } : state(d);
      return [{ id: "table-create", label: `${o.text("canvas_menu_insert_table")}…`, icon: "mdi:table-large-plus", ...s, run: () => void (s.disabled ? undefined : openCreate()) }];
    }
    // The entries are about this sheet's table, however long the menu stays open.
    const at = pinned(d);
    const opts: SheetMenuItem[] = OPTIONS.map((x) => {
      const on = x.on(table);
      const s = state(d, o.text(x.tip));
      return { id: x.id, label: o.text(x.label), checked: on, ...s, run: () => void (s.disabled ? undefined : at.setOptions(table.name, x.set(!on))) };
    });
    const s = state(d);
    const children: SheetMenuItem[] = [
      ...opts,
      { id: "table-resize", label: `${o.text("canvas_table_resize")}…`, icon: "mdi:resize", separatorBefore: true, ...s, run: () => void (s.disabled ? undefined : openResize(at, table)) },
      { id: "table-convert", label: `${o.text("canvas_table_convert_range")}…`, icon: "mdi:table-arrow-right", ...s, run: () => void (s.disabled ? undefined : convert(at, table)) },
    ];
    return [{ id: "table-design-menu", label: o.text("canvas_table_design"), icon: "mdi:table-cog", children, run: () => {} }];
  }

  /** ⌘T / Ctrl+T outside a table opens Create table; true when the key was taken. */
  function handleKey(e: KeyboardEvent): boolean {
    if (!(e.metaKey || e.ctrlKey) || e.shiftKey || e.altKey || e.key.toLowerCase() !== "t") return false;
    const d = writes();
    if (!d) return false;
    e.preventDefault();
    const ext = d.binary();
    if (ext) o.notify("binary_off_table_design", { ext }, true);
    else if (!tableHere(d)) void openCreate();
    return true;
  }

  return { menuItems, handleKey, openCreate };
}

export type SheetTableDesign = ReturnType<typeof useSheetTableDesign>;

/** The cell menu's entries of the table the selection is in (`editor.tables.menu`), none outside one. */
export function sheetTableItems(o: {
  tables: Pick<SheetTableEdit, "menu"> | undefined;
  selection: CellRect;
  /** Asks before a column that formulas name is deleted. */
  ask: Pick<SheetQuestions, "confirm">;
  text: SheetText;
}): SheetMenuItem[] {
  /** Deleting table columns that formulas name: a warning before the `#REF!`s. */
  const confirmRef = () =>
    o.ask.confirm({ title: o.text("canvas_table_cols_ref_title"), message: o.text("canvas_table_cols_ref_message"), confirmLabel: o.text("btn_delete"), cancelLabel: o.text("btn_cancel"), destructive: true });
  return (o.tables?.menu(o.selection, confirmRef) ?? []).map((e) => ({
    id: e.id,
    label: o.text(e.labelKey),
    icon: e.icon,
    disabled: e.disabled,
    ...(e.binary ? { hint: o.text("binary_off_table_menu", { ext: e.binary }) } : {}),
    run: () => void e.run(),
  }));
}
