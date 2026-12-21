/**
 * Part of amba-office-render (the source of this module).
 *
 * Selection and keyboard navigation of a grid, headless, in sheet coordinates (0-based rows and
 * columns): the active cell, the anchor of a range, moves that skip hidden rows and columns and
 * treat a merge as one cell, Ctrl/Cmd+arrows to the data edge (Excel's rule), Home/End,
 * PgUp/PgDn, Tab and Enter.
 *
 * Several ranges (Excel's ⌘-click): the range of `anchor` and `active` is always the last one,
 * the one holding the active cell; `extra` holds the earlier ones. A plain move or click drops
 * the extra ranges, ⇧ extends the last one.
 *
 * The state is plain data and every function returns a new state (fields it does not change
 * keep their identity), so a host can keep it in its own reactive store. Side effects stay with
 * the host: scrolling the active cell into view and loading tiles (`dataEdge` takes the cell
 * reader as a parameter).
 *
 * Whole rows, whole columns and the whole sheet reach past the grid's laid-out rows and
 * columns (to `SHEET_ROWS` / `SHEET_COLS`, as in Excel); such a range is kept as `rect`, and
 * the active cell stays a laid-out cell inside it. ⌘A is Excel's: the current region around
 * the active cell, then the whole sheet (`selectAll`); inside an Excel table its data, then the
 * whole table, then the sheet (the layout's `tables`). The corner selects the sheet
 * (`selectSheet`). Ctrl+Space selects the whole columns of the selection and ⇧Space its whole
 * rows (`selectAxis`); inside a table the column's data, then with header and totals, then the
 * sheet column, and the table row, then the sheet row. All keep the active cell.
 */
import type { CellRect } from "../grid/geometry.js";
import { SHEET_COLS, SHEET_ROWS } from "./structureEdit.js";
import { tableRowAtTab, type EditTable } from "./tableEdit.js";

/** A cell of the sheet, 0-based. */
export interface GridCell {
  row: number;
  col: number;
}

/** The selection: the active cell, the anchor of the last range, and the earlier ranges (⌘-click), grown over merges. */
export interface SelectionState {
  active: GridCell;
  anchor: GridCell;
  extra: CellRect[];
  /** The last range when it is not spanned by `anchor`…`active`: whole rows or columns
   * (reaching `SHEET_COLS` / `SHEET_ROWS`), the sheet, or a ⌘A region around the kept active
   * cell. A move, click or ⇧-extend drops it. Absent or null: `anchor`…`active`. */
  rect?: CellRect | null;
}

/** One axis of the sheet, as the selection uses it (an `Axis` fits). */
export interface SelectionAxis {
  readonly count: number;
  hidden(i: number): boolean;
  nextVisible(i: number): number;
  prevVisible(i: number): number;
  step(i: number, steps: number): number;
}

/** The sheet's geometry, as the selection uses it (a `SheetGeometry` fits). */
export interface SelectionGeometry {
  readonly rows: SelectionAxis;
  readonly cols: SelectionAxis;
  readonly lastRow: number;
  readonly lastCol: number;
  mergeAt(row: number, col: number): CellRect | null | undefined;
  expand(rect: CellRect): CellRect;
}

/** Tiles loaded at most while looking for a data edge; past it the move stops there. */
export const EDGE_SCAN_LIMIT = 20_000;

const cells = (r: CellRect) => (r.lastRow - r.firstRow + 1) * (r.lastCol - r.firstCol + 1);
const has = (r: CellRect, row: number, col: number) => row >= r.firstRow && row <= r.lastRow && col >= r.firstCol && col <= r.lastCol;

/** A1 selected, nothing else. */
export function initialSelection(): SelectionState {
  return { active: { row: 0, col: 0 }, anchor: { row: 0, col: 0 }, extra: [] };
}

/** `r` without the cell (row, col): up to four rectangles (above, below, left, right). */
export function withoutCell(r: CellRect, row: number, col: number): CellRect[] {
  if (!has(r, row, col)) return [r];
  const out: CellRect[] = [];
  if (row > r.firstRow) out.push({ ...r, lastRow: row - 1 });
  if (row < r.lastRow) out.push({ ...r, firstRow: row + 1 });
  if (col > r.firstCol) out.push({ firstRow: row, lastRow: row, firstCol: r.firstCol, lastCol: col - 1 });
  if (col < r.lastCol) out.push({ firstRow: row, lastRow: row, firstCol: col + 1, lastCol: r.lastCol });
  return out;
}

/** `r` without every cell of the merge `m`. */
export function withoutRect(r: CellRect, m: CellRect): CellRect[] {
  let out = [r];
  for (let row = m.firstRow; row <= m.lastRow; row++) for (let col = m.firstCol; col <= m.lastCol; col++) out = out.flatMap((x) => withoutCell(x, row, col));
  return out;
}

/** Whether (row, col) lies in one of `ranges`. */
export function rangesHave(ranges: readonly CellRect[], row: number, col: number): boolean {
  return ranges.some((r) => has(r, row, col));
}

/** The whole sheet, A1:XFD1048576. */
export const SHEET_RECT: Readonly<CellRect> = Object.freeze({ firstRow: 0, firstCol: 0, lastRow: SHEET_ROWS - 1, lastCol: SHEET_COLS - 1 });

const sameRect = (a: CellRect, b: CellRect) => a.firstRow === b.firstRow && a.lastRow === b.lastRow && a.firstCol === b.firstCol && a.lastCol === b.lastCol;

/** Whether `r` is the whole sheet. */
export function isWholeSheet(r: CellRect): boolean {
  return r.firstRow <= 0 && r.firstCol <= 0 && r.lastRow >= SHEET_ROWS - 1 && r.lastCol >= SHEET_COLS - 1;
}

/**
 * `r` for a consumer that reads or writes its cells (copy, stats, clear, format): an axis that
 * runs to the sheet's end (whole columns to row 1048576, whole rows to XFD) is cut at the used
 * range's last row / column. An axis that stops short of the sheet's end is left as it is.
 * Null when the cut leaves nothing (whole columns on an empty sheet).
 */
export function clampToUsed(r: CellRect, used: { lastRow: number; lastCol: number }): CellRect | null {
  const lastRow = r.lastRow >= SHEET_ROWS - 1 ? Math.min(r.lastRow, used.lastRow) : r.lastRow;
  const lastCol = r.lastCol >= SHEET_COLS - 1 ? Math.min(r.lastCol, used.lastCol) : r.lastCol;
  return lastRow < r.firstRow || lastCol < r.firstCol ? null : { ...r, lastRow, lastCol };
}

/** The last range (`rect`, else anchor to active), grown over merges. */
export function selectionRange(geo: SelectionGeometry | null, s: Pick<SelectionState, "active" | "anchor" | "rect">): CellRect {
  if (s.rect) return geo && !isWholeSheet(s.rect) ? geo.expand(s.rect) : s.rect;
  const a = s.anchor;
  const b = s.active;
  const rect = { firstRow: Math.min(a.row, b.row), lastRow: Math.max(a.row, b.row), firstCol: Math.min(a.col, b.col), lastCol: Math.max(a.col, b.col) };
  return geo?.expand(rect) ?? rect;
}

/** Every range, the last one last; `range` is the last one when already computed. */
export function selectionRanges(geo: SelectionGeometry | null, s: SelectionState, range = selectionRange(geo, s)): CellRect[] {
  return s.extra.length ? [...s.extra, range] : [range];
}

/** Whether more than one cell (or one merge) is selected. */
export function selectionIsRange(geo: SelectionGeometry | null, s: SelectionState, range = selectionRange(geo, s)): boolean {
  if (s.extra.length) return true;
  const r = range;
  const m = geo?.mergeAt(s.active.row, s.active.col);
  if (m) return !(r.firstRow === m.firstRow && r.lastRow === m.lastRow && r.firstCol === m.firstCol && r.lastCol === m.lastCol);
  return r.firstRow !== r.lastRow || r.firstCol !== r.lastCol;
}

/** `c` inside the sheet, on the next visible row and column. */
export function clampCell(geo: SelectionGeometry | null, c: GridCell): GridCell {
  if (!geo) return c;
  const row = geo.rows.nextVisible(Math.max(0, Math.min(c.row, geo.rows.count - 1)));
  const col = geo.cols.nextVisible(Math.max(0, Math.min(c.col, geo.cols.count - 1)));
  return { row, col };
}

/** The top-left cell of the merge holding `c`, else `c`. */
export function snapCell(geo: SelectionGeometry | null, c: GridCell): GridCell {
  const m = geo?.mergeAt(c.row, c.col);
  return m ? { row: m.firstRow, col: m.firstCol } : c;
}

/** One step (or `n`) from `c` in a direction, leaving a merge by its far edge, skipping hidden rows and columns. */
export function stepFrom(geo: SelectionGeometry | null, c: GridCell, dr: number, dc: number, n = 1): GridCell {
  if (!geo) return c;
  const m = geo.mergeAt(c.row, c.col);
  let { row, col } = c;
  if (m) {
    if (dr > 0) row = m.lastRow;
    if (dr < 0) row = m.firstRow;
    if (dc > 0) col = m.lastCol;
    if (dc < 0) col = m.firstCol;
  }
  if (dr) row = geo.rows.step(row, dr * n);
  if (dc) col = geo.cols.step(col, dc * n);
  return { row, col };
}

/** Selects a cell (a merge selects its top-left cell); `extend` keeps the anchor and the
 * earlier ranges, else they are dropped. The host then reveals the active cell. */
export function selectCell(geo: SelectionGeometry | null, s: SelectionState, row: number, col: number, extend = false): SelectionState {
  const c = clampCell(geo, { row, col });
  const extra = !extend && s.extra.length ? [] : s.extra;
  const active = extend ? c : snapCell(geo, c);
  const anchor = extend ? s.anchor : active;
  return { active, anchor, extra };
}

/** Selects `r`; `keep` keeps the earlier ranges (a drag after ⌘-click, a ⌘-click on a header).
 * `r.firstRow`/`r.firstCol` is the anchor side. A range inside the laid-out grid: the anchor
 * there, the active cell at the other corner. A range reaching past it (whole rows to
 * `SHEET_COLS - 1`, whole columns to `SHEET_ROWS - 1`, the sheet) is kept whole as `rect`, with
 * the anchor and active cell on its anchor-side cell (Excel's header click: the column's first
 * cell is active). */
export function selectRect(geo: SelectionGeometry | null, s: SelectionState, r: CellRect, keep = false): SelectionState {
  const extra = !keep && s.extra.length ? [] : s.extra;
  const anchor = clampCell(geo, { row: r.firstRow, col: r.firstCol });
  if (geo && (Math.max(r.firstRow, r.lastRow) > geo.rows.count - 1 || Math.max(r.firstCol, r.lastCol) > geo.cols.count - 1)) {
    const lim = (v: number, n: number) => Math.max(0, Math.min(v, n - 1));
    const rect = {
      firstRow: lim(Math.min(r.firstRow, r.lastRow), SHEET_ROWS),
      lastRow: lim(Math.max(r.firstRow, r.lastRow), SHEET_ROWS),
      firstCol: lim(Math.min(r.firstCol, r.lastCol), SHEET_COLS),
      lastCol: lim(Math.max(r.firstCol, r.lastCol), SHEET_COLS),
    };
    return { anchor, active: anchor, extra, rect };
  }
  return { anchor, active: clampCell(geo, { row: r.lastRow, col: r.lastCol }), extra };
}

/** Selects `r` (dropping the earlier ranges) with the active cell kept where it is when it
 * lies in `r`, else on `r`'s first cell; the anchor goes to the active cell. */
export function selectKeepingActive(geo: SelectionGeometry | null, s: SelectionState, r: CellRect): SelectionState {
  const active = has(r, s.active.row, s.active.col) ? s.active : clampCell(geo, { row: r.firstRow, col: r.firstCol });
  const extra = s.extra.length ? [] : s.extra;
  return { active, anchor: active, extra, rect: { ...r } };
}

/** The corner (Select All): the whole sheet, the active cell kept (Excel). */
export function selectSheet(geo: SelectionGeometry | null, s: SelectionState): SelectionState {
  return selectKeepingActive(geo, s, SHEET_RECT);
}

/** Reads whether a cell holds a value; may load its tile (a promise) or answer at once. */
export type CellFilled = (row: number, col: number) => boolean | Promise<boolean>;

/** Whether any cell of rows r0..r1 × cols c0..c1 is filled; synchronous while `filled` is. */
function anyFilled(filled: CellFilled, r0: number, r1: number, c0: number, c1: number): boolean | Promise<boolean> {
  for (let row = r0; row <= r1; row++) {
    for (let col = c0; col <= c1; col++) {
      const v = filled(row, col);
      if (v === true) return true;
      if (v !== false) return rest(v, row, col);
    }
  }
  return false;
  async function rest(first: Promise<boolean>, row0: number, col0: number): Promise<boolean> {
    if (await first) return true;
    for (let row = row0; row <= r1; row++) {
      for (let col = row === row0 ? col0 + 1 : c0; col <= c1; col++) if (await filled(row, col)) return true;
    }
    return false;
  }
}

/**
 * Excel's current region around `at` (Ctrl+Shift+*): the block of cells reached from `at`
 * through filled neighbours, diagonals included, bounded by empty rows and columns. `at`
 * itself may be empty. Only cells within the used range (`bounds.lastRow`/`lastCol`) are read:
 * past it every cell is empty. Each side grows a line at a time, reading only that line, so a
 * block of n rows × k columns costs about n·k reads (a 1M-row column stays fast with a
 * synchronous reader). Merges are not grown over here (`selectionRange` does that).
 */
export async function currentRegion(bounds: { lastRow: number; lastCol: number }, at: GridCell, filled: CellFilled): Promise<CellRect> {
  const r: CellRect = { firstRow: at.row, lastRow: at.row, firstCol: at.col, lastCol: at.col };
  const R = bounds.lastRow;
  const C = bounds.lastCol;
  if (R < 0 || C < 0) return r;
  const line = (r0: number, r1: number, c0: number, c1: number): boolean | Promise<boolean> => {
    r0 = Math.max(0, r0);
    c0 = Math.max(0, c0);
    r1 = Math.min(R, r1);
    c1 = Math.min(C, c1);
    return r1 >= r0 && c1 >= c0 && anyFilled(filled, r0, r1, c0, c1);
  };
  // Awaits only when the reader returned a promise: a synchronous reader runs without yielding.
  const grow = async (more: () => boolean, next: () => boolean | Promise<boolean>, step: () => void): Promise<boolean> => {
    let grew = false;
    while (more()) {
      let v = next();
      if (typeof v !== "boolean") v = await v;
      if (!v) break;
      step();
      grew = true;
    }
    return grew;
  };
  // Each pass grows every side as far as it goes; the region only grows, so this ends.
  for (;;) {
    const down = await grow(() => r.lastRow < R, () => line(r.lastRow + 1, r.lastRow + 1, r.firstCol - 1, r.lastCol + 1), () => r.lastRow++);
    const up = await grow(() => r.firstRow > 0, () => line(r.firstRow - 1, r.firstRow - 1, r.firstCol - 1, r.lastCol + 1), () => r.firstRow--);
    const right = await grow(() => r.lastCol < C, () => line(r.firstRow - 1, r.lastRow + 1, r.lastCol + 1, r.lastCol + 1), () => r.lastCol++);
    const left = await grow(() => r.firstCol > 0, () => line(r.firstRow - 1, r.lastRow + 1, r.firstCol - 1, r.firstCol - 1), () => r.firstCol--);
    if (!(down || up || right || left)) break;
  }
  return r;
}

/** A table as ⌘A reads it (a `SheetTable` of the layout fits). */
export interface SelectAllTable {
  range: CellRect;
  headerRows: number;
  totalsRows: number;
}

/** The data rows of `t` (no header, no totals); null when it has none. */
export function tableDataRect(t: SelectAllTable): CellRect | null {
  const firstRow = t.range.firstRow + Math.max(0, t.headerRows);
  const lastRow = t.range.lastRow - Math.max(0, t.totalsRows);
  return firstRow <= lastRow ? { ...t.range, firstRow, lastRow } : null;
}

/**
 * Excel's ⌘A steps in a table, or null when the active cell is in no table: in the data rows
 * the data first, then the whole table (header and totals included), then the sheet; on the
 * header (or totals) row the whole table, then the sheet. The step follows from the current
 * selection (`range`, one range): the data selected → the table; the table selected → the
 * sheet; anything else → the first step. With several ranges (`extra`) the steps start over.
 */
export function tableSelectAllRect(s: SelectionState, range: CellRect, tables: readonly SelectAllTable[]): CellRect | null {
  const { row, col } = s.active;
  const t = tables.find((x) => has(x.range, row, col));
  if (!t) return null;
  const data = tableDataRect(t);
  const one = !s.extra.length;
  if (one && sameRect(range, t.range)) return { ...SHEET_RECT };
  if (data && has(data, row, col)) return one && sameRect(range, data) ? { ...t.range } : data;
  return { ...t.range };
}

/**
 * The range ⌘A / Ctrl+A selects next (Excel). With the active cell in one of `tables` (the
 * layout's `tables`), the table steps of {@link tableSelectAllRect}. Else the current region
 * around the active cell; the whole sheet when that region is the active cell alone (an empty
 * or isolated cell), when the region is already the selection (a second ⌘A), or when the sheet
 * already is.
 */
export async function selectAllRect(
  geo: SelectionGeometry | null,
  s: SelectionState,
  filled: CellFilled,
  tables?: readonly SelectAllTable[] | null,
): Promise<CellRect> {
  if (!geo) return { ...SHEET_RECT };
  const range = selectionRange(geo, s);
  if (isWholeSheet(range)) return { ...SHEET_RECT };
  const inTable = tables?.length ? tableSelectAllRect(s, range, tables) : null;
  if (inTable) return inTable;
  const one = geo.expand({ firstRow: s.active.row, lastRow: s.active.row, firstCol: s.active.col, lastCol: s.active.col });
  const region = geo.expand(await currentRegion(geo, s.active, filled));
  if (sameRect(region, one) || (!s.extra.length && sameRect(range, region))) return { ...SHEET_RECT };
  return region;
}

/** ⌘A / Ctrl+A: `selectAllRect` selected, the active cell kept. `tables`: the layout's tables. */
export async function selectAll(
  geo: SelectionGeometry | null,
  s: SelectionState,
  filled: CellFilled,
  tables?: readonly SelectAllTable[] | null,
): Promise<SelectionState> {
  return selectKeepingActive(geo, s, await selectAllRect(geo, s, filled, tables));
}

/** Ctrl+Space selects columns, ⇧Space rows (`selectAxis`). */
export type SelectAxis = "col" | "row";

const within = (r: CellRect, outer: CellRect) => r.firstRow >= outer.firstRow && r.lastRow <= outer.lastRow && r.firstCol >= outer.firstCol && r.lastCol <= outer.lastCol;

/**
 * Excel's Ctrl+Space (`col`) / ⇧Space (`row`) steps in a table, or null when the active cell is
 * in no table or the selection (`range`, the last one) reaches outside it. Ctrl+Space: the
 * selected columns' data rows, then those columns with the header and totals rows, then the
 * whole sheet columns. ⇧Space: the selected rows across the table, then the whole sheet rows.
 * The step follows from the current selection; with several ranges (`extra`) they start over.
 */
export function tableAxisRect(s: SelectionState, range: CellRect, axis: SelectAxis, tables: readonly SelectAllTable[]): CellRect | null {
  const t = tables.find((x) => has(x.range, s.active.row, s.active.col));
  if (!t || !within(range, t.range)) return null;
  const one = !s.extra.length;
  if (axis === "row") {
    const inTable = { ...range, firstCol: t.range.firstCol, lastCol: t.range.lastCol };
    return one && sameRect(range, inTable) ? { ...range, firstCol: 0, lastCol: SHEET_COLS - 1 } : inTable;
  }
  const data = tableDataRect(t) ?? t.range;
  const cols = { firstCol: range.firstCol, lastCol: range.lastCol };
  const steps: CellRect[] = [
    { firstRow: data.firstRow, lastRow: data.lastRow, ...cols },
    { firstRow: t.range.firstRow, lastRow: t.range.lastRow, ...cols },
    { firstRow: 0, lastRow: SHEET_ROWS - 1, ...cols },
  ];
  const at = one ? steps.findIndex((x) => sameRect(range, x)) : -1;
  if (at < 0) return steps[0];
  // The next step that selects more (data and table are the same without header and totals).
  return steps.slice(at + 1).find((x) => !sameRect(x, steps[at])) ?? steps[2];
}

/**
 * The range Ctrl+Space (`col`) or ⇧Space (`row`) selects next (Excel). In one of `tables` (the
 * layout's), the table steps of {@link tableAxisRect}; elsewhere the whole sheet columns (rows)
 * of the selection.
 */
export function selectAxisRect(geo: SelectionGeometry | null, s: SelectionState, axis: SelectAxis, tables?: readonly SelectAllTable[] | null): CellRect {
  const range = selectionRange(geo, s);
  const inTable = tables?.length ? tableAxisRect(s, range, axis, tables) : null;
  if (inTable) return inTable;
  return axis === "col" ? { ...range, firstRow: 0, lastRow: SHEET_ROWS - 1 } : { ...range, firstCol: 0, lastCol: SHEET_COLS - 1 };
}

/** Ctrl+Space / ⇧Space: `selectAxisRect` selected, the active cell kept. */
export function selectAxis(geo: SelectionGeometry | null, s: SelectionState, axis: SelectAxis, tables?: readonly SelectAllTable[] | null): SelectionState {
  return selectKeepingActive(geo, s, selectAxisRect(geo, s, axis, tables));
}

/** ⌘-click on a header: `r` becomes a new last range beside the others. */
export function addRect(geo: SelectionGeometry | null, s: SelectionState, r: CellRect): SelectionState {
  return selectRect(geo, { ...s, extra: [...s.extra, selectionRange(geo, s)] }, r, true);
}

/** ⌘-click on a cell: a new one-cell range, or, on a selected cell, that cell taken out of
 * the selection (the state unchanged when it is the only cell selected). */
export function toggleCell(geo: SelectionGeometry | null, s: SelectionState, row: number, col: number): SelectionState {
  const c = snapCell(geo, clampCell(geo, { row, col }));
  const range = selectionRange(geo, s);
  const all = selectionRanges(geo, s, range);
  if (!rangesHave(all, c.row, c.col)) return { extra: [...s.extra, range], anchor: c, active: c };
  if (all.length === 1 && cells(all[0]) === 1) return s;
  const m = geo?.mergeAt(c.row, c.col);
  const left = all.flatMap((r) => (m ? withoutRect(r, m) : withoutCell(r, c.row, c.col)));
  if (!left.length) return s;
  const last = left[left.length - 1];
  return { extra: left.slice(0, -1), anchor: { row: last.lastRow, col: last.lastCol }, active: { row: last.firstRow, col: last.firstCol } };
}

/** An arrow move from the active cell (`n` steps), selecting where it lands. */
export function moveSelection(geo: SelectionGeometry | null, s: SelectionState, dr: number, dc: number, extend = false, n = 1): SelectionState {
  const to = stepFrom(geo, s.active, dr, dc, n);
  return selectCell(geo, s, to.row, to.col, extend);
}

/** Excel's Ctrl+arrow from the active cell: through a block of values to its last one, else to
 * the next value, else to the end of the sheet. `hasValue` reads a cell, loading its tile when
 * needed; at most `EDGE_SCAN_LIMIT` cells are read. */
export async function dataEdge(
  geo: SelectionGeometry | null,
  s: SelectionState,
  dr: number,
  dc: number,
  hasValue: (row: number, col: number) => Promise<boolean>,
): Promise<GridCell> {
  const start = s.active;
  if (!geo) return start;
  const axis = dr ? geo.rows : geo.cols;
  const last = dr ? geo.lastRow : geo.lastCol;
  const dir = dr || dc;
  const at = (i: number): GridCell => (dr ? { row: i, col: start.col } : { row: start.row, col: i });
  const pos = dr ? start.row : start.col;
  const end = dir > 0 ? axis.prevVisible(axis.count - 1) : axis.nextVisible(0);
  const next = (i: number) => axis.step(i, dir);
  let i = pos;
  let n = next(i);
  if (n === i) return start;
  const here = await hasValue(at(i).row, at(i).col);
  const there = await hasValue(at(n).row, at(n).col);
  let steps = 0;
  if (here && there) {
    // To the last value of this block.
    while (steps++ < EDGE_SCAN_LIMIT) {
      const k = next(n);
      if (k === n || !(await hasValue(at(k).row, at(k).col))) return at(n);
      n = k;
    }
    return at(n);
  }
  // To the next value, or the end.
  i = n;
  while (steps++ < EDGE_SCAN_LIMIT) {
    if (await hasValue(at(i).row, at(i).col)) return at(i);
    if (dir > 0 && i > last) return at(end);
    const k = next(i);
    if (k === i) return at(i);
    i = k;
  }
  return at(i);
}

/** The parts of a key event the selection reads. */
export interface SelectionKey {
  key: string;
  ctrlKey?: boolean;
  metaKey?: boolean;
  shiftKey?: boolean;
}

/** What a navigation key does; the host runs it (and reveals the active cell after a move or select). */
export type SelectionKeyAction =
  /** `moveSelection(geo, s, dr, dc, extend, n)`. */
  | { kind: "move"; dr: number; dc: number; extend: boolean; n: number }
  /** `dataEdge(geo, s, dr, dc, …)`, then `selectCell` there with `extend`. */
  | { kind: "edge"; dr: number; dc: number; extend: boolean }
  /** `selectCell(geo, s, row, col, extend)`. */
  | { kind: "select"; row: number; col: number; extend: boolean }
  /** `selectRect(geo, s, rect)` (no reveal). */
  | { kind: "selectRect"; rect: CellRect }
  /** ⌘A / Ctrl+A: `selectAll(geo, s, filled, layout.tables)` (no reveal). */
  | { kind: "selectAll" }
  /** Tab on the last cell of an Excel table: add a row to `table` (`createTableEdit().addRow`),
   * then select (row, col), the new row's first cell. Only with the layout's `tables` given. */
  | { kind: "addTableRow"; table: string; row: number; col: number }
  /** Ctrl+Space (`col`) / ⇧Space (`row`): `selectAxis(geo, s, axis, layout.tables)` (no reveal). */
  | { kind: "selectAxis"; axis: SelectAxis };

const ARROWS: Record<string, [number, number]> = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] };

/** The action of a navigation key; null when the key is not one (or there is no geometry).
 * `pageRows` (visible rows of the scrolling pane) is read only for PgUp/PgDn. `tables` (the
 * layout's): Tab on a table's last cell adds a table row. Copy and Esc are the host's. */
export function selectionKeyAction(
  e: SelectionKey,
  geo: SelectionGeometry | null,
  s: SelectionState,
  pageRows: () => number,
  tables?: readonly EditTable[] | null,
): SelectionKeyAction | null {
  if (!geo) return null;
  const mod = !!(e.ctrlKey || e.metaKey);
  const shift = !!e.shiftKey;
  const arrow = ARROWS[e.key];
  if (arrow) return mod ? { kind: "edge", dr: arrow[0], dc: arrow[1], extend: shift } : { kind: "move", dr: arrow[0], dc: arrow[1], extend: shift, n: 1 };
  switch (e.key) {
    case "Tab": {
      // Tab on a table's last cell (one cell selected) grows the table, as in Excel.
      const grow = !shift && !mod && tables?.length && !selectionIsRange(geo, s) ? tableRowAtTab(tables, s.active) : null;
      if (grow) return { kind: "addTableRow", ...grow };
      return { kind: "move", dr: 0, dc: shift ? -1 : 1, extend: false, n: 1 };
    }
    case "Enter":
      return { kind: "move", dr: shift ? -1 : 1, dc: 0, extend: false, n: 1 };
    case "Home":
      return mod ? { kind: "select", row: 0, col: 0, extend: shift } : { kind: "select", row: s.active.row, col: 0, extend: shift };
    case "End":
      return mod
        ? { kind: "select", row: Math.max(0, geo.lastRow), col: Math.max(0, geo.lastCol), extend: shift }
        : { kind: "select", row: s.active.row, col: Math.max(0, geo.lastCol), extend: shift };
    case "PageDown":
      return { kind: "move", dr: 1, dc: 0, extend: shift, n: pageRows() };
    case "PageUp":
      return { kind: "move", dr: -1, dc: 0, extend: shift, n: pageRows() };
  }
  if (mod && e.key.toLowerCase() === "a") return { kind: "selectAll" };
  if (e.key === " " && e.ctrlKey && !e.metaKey && !shift) return { kind: "selectAxis", axis: "col" };
  if (e.key === " " && shift && !mod) return { kind: "selectAxis", axis: "row" };
  return null;
}
