/**
 * Where the caret or the selection sits in a Word table: maps layout paragraphs to the
 * address `docx_table_edit` takes (table index, grid row and column, a rectangle of cells) from
 * the layout's `tables` (Rust `docx_layout::TableMap`). Pure functions.
 *
 * Tables of headers and footers are in the layout's `storyTables`, their cells hold story
 * paragraph ids; `allTables` joins both lists, and a target in a header names the `part` and the table's
 * index inside it (the command then runs on that part, `addressOf`'s target).
 */
import type { DocxCellRect, DocxTableCell, DocxTableMap, DocxPageLayout } from "./types";

export interface TableTarget {
  /** Index among the body's tables, or among the part's when `part` is set. */
  table: number;
  /** The header or footer part the table is in (a body table has none). */
  part?: string;
  /** The cells the edit applies to (the cell at a caret, the bounding box of a selection). */
  rect: DocxCellRect;
  /** The table's size in rows and grid columns. */
  rows: number;
  cols: number;
  /** The rectangle's top-left cell is merged (spans several columns or rows). */
  anchorMerged: boolean;
  /** The rows a row insert goes next to and counts: the caret's own row when the caret or the
   * selection stays in one cell, also one merged down (Word adds one row there, inside the merge
   * or below it), else the rectangle's rows. */
  rowRange: { row: number; rows: number };
  /** The columns a column delete removes: the caret's own column when the caret or the selection
   * stays in one cell, also one merged across (Word narrows the merge), else the rectangle's columns. */
  colRange: { col: number; cols: number };
  /** `w:tblGrid` column widths, twips (empty when the layout did not say). */
  grid: number[];
  /** Leading rows that repeat as the table's header. */
  headerRows: number;
}

/** A cell with the rows it covers (a `vMerge` cell reaches into the rows below). */
interface Placed {
  cell: DocxTableCell;
  rowSpan: number;
}

function placed(t: DocxTableMap): Placed[] {
  const out: Placed[] = [];
  for (const cell of t.cells) {
    if (cell.vMerge === 2) continue;
    let rowSpan = 1;
    if (cell.vMerge === 1) {
      // The `continue` cells straight below, in the same grid column.
      while (t.cells.some((c) => c.vMerge === 2 && c.row === cell.row + rowSpan && c.col === cell.col)) rowSpan++;
    }
    out.push({ cell, rowSpan });
  }
  return out;
}

/** The body's tables followed by those of headers and footers (cached per layout, so the list keeps its identity). */
const joined = new WeakMap<DocxPageLayout, DocxTableMap[]>();
export function allTables(l: DocxPageLayout | null | undefined): DocxTableMap[] | undefined {
  if (!l) return undefined;
  if (!l.storyTables?.length) return l.tables;
  let out = joined.get(l);
  if (!out) joined.set(l, (out = [...(l.tables ?? []), ...l.storyTables]));
  return out;
}

/** The index a table is addressed by: its place among the body's tables, or inside its part. */
const indexOf = (tables: DocxTableMap[], i: number) => tables[i].index ?? i;

/** The table and the cell holding body paragraph `paragraph` (null outside tables). */
export function cellOfParagraph(tables: DocxTableMap[] | undefined, paragraph: number): { table: number; cell: DocxTableCell } | null {
  for (let i = 0; i < (tables?.length ?? 0); i++) {
    const cell = tables![i].cells.find((c) => paragraph >= c.first && paragraph <= c.last);
    if (cell) return { table: i, cell };
  }
  return null;
}

/** Where Tab (`dir` 1) or Shift+Tab (-1) goes from the cell holding `paragraph`: the neighbour cell in
 * reading order (a vertically merged cell's continuation has no text and is skipped), "end" after
 * the table's last cell, "start" before its first; null outside tables. */
export function adjacentCell(tables: DocxTableMap[] | undefined, paragraph: number, dir: 1 | -1): DocxTableCell | "end" | "start" | null {
  const here = cellOfParagraph(tables, paragraph);
  if (!here) return null;
  const order = tables![here.table].cells.filter((c) => c.vMerge !== 2).sort((a, b) => a.row - b.row || a.col - b.col);
  const at = order.indexOf(here.cell);
  const next = order[at + dir];
  if (at < 0) return null;
  return next ?? (dir > 0 ? "end" : "start");
}

/** The size of a table: rows, grid columns. */
export function tableSize(t: DocxTableMap): { rows: number; cols: number } {
  let rows = 0;
  let cols = 0;
  for (const c of t.cells) {
    rows = Math.max(rows, c.row + 1);
    cols = Math.max(cols, c.col + c.colSpan);
  }
  return { rows, cols };
}

/** The rectangle a cell covers (a continue cell: the merged cell it belongs to). */
function extent(t: DocxTableMap, cell: DocxTableCell): DocxCellRect {
  let c = cell;
  if (c.vMerge === 2) {
    const start = t.cells.find((x) => x.vMerge === 1 && x.col === c.col && x.row < c.row && x.row + (placed(t).find((p) => p.cell === x)?.rowSpan ?? 1) > c.row);
    if (start) c = start;
  }
  const rowSpan = placed(t).find((p) => p.cell === c)?.rowSpan ?? 1;
  return { row: c.row, col: c.col, rows: rowSpan, cols: c.colSpan };
}

/**
 * The target for a caret in `paragraph`, or for a selection from `from` to `to` (paragraphs);
 * null when the caret is outside tables or the selection leaves its table.
 */
export function tableTarget(tables: DocxTableMap[] | undefined, from: number, to: number = from): TableTarget | null {
  const a = cellOfParagraph(tables, from);
  const b = from === to ? a : cellOfParagraph(tables, to);
  if (!a || !b || a.table !== b.table) return null;
  const map = tables![a.table];
  const ra = extent(map, a.cell);
  const rb = extent(map, b.cell);
  const row = Math.min(ra.row, rb.row);
  const col = Math.min(ra.col, rb.col);
  const rect: DocxCellRect = {
    row,
    col,
    rows: Math.max(ra.row + ra.rows, rb.row + rb.rows) - row,
    cols: Math.max(ra.col + ra.cols, rb.col + rb.cols) - col,
  };
  const anchor = map.cells.find((c) => c.row === rect.row && c.col === rect.col && c.vMerge !== 2) ?? a.cell;
  const anchorExtent = extent(map, anchor);
  const size = tableSize(map);
  const one = a.cell === b.cell;
  const rowRange = one ? { row: a.cell.row, rows: 1 } : { row: rect.row, rows: rect.rows };
  const colRange = one ? { col: a.cell.col, cols: 1 } : { col: rect.col, cols: rect.cols };
  return { table: indexOf(tables!, a.table), ...(map.part ? { part: map.part } : {}), rect, rows: size.rows, cols: size.cols, anchorMerged: anchorExtent.rows > 1 || anchorExtent.cols > 1, rowRange, colRange, grid: map.grid ?? [], headerRows: map.headerRows ?? 0 };
}

/** The first body paragraph of table `table` (of `part` for a header or footer table): where the
 * caret goes after the table is deleted, since the paragraph after it then has this index. */
export function firstParagraphOfTable(tables: DocxTableMap[] | undefined, table: number, part?: string): number | null {
  const map = tables?.find((m, i) => m.part === part && (m.index ?? i) === table);
  return map?.cells.length ? Math.min(...map.cells.map((c) => c.first)) : null;
}

/** The paragraph where the caret goes in cell (`row`, `col`) of table `table`: its first one. */
export function paragraphOfCell(tables: DocxTableMap[] | undefined, table: number, row: number, col: number, part?: string): number | null {
  const map = tables?.find((m, i) => m.part === part && (m.index ?? i) === table);
  if (!map) return null;
  const size = tableSize(map);
  const r = Math.min(Math.max(row, 0), size.rows - 1);
  const c = Math.min(Math.max(col, 0), size.cols - 1);
  let hit = map.cells.find((x) => x.row === r && x.col <= c && c < x.col + x.colSpan);
  if (hit?.vMerge === 2) hit = placed(map).find((p) => p.cell.vMerge === 1 && p.cell.col === hit!.col && p.cell.row <= r && r < p.cell.row + p.rowSpan)?.cell ?? hit;
  return hit ? hit.first : null;
}

/** What the table menu can do for a target. */
export interface TableMenuState {
  inTable: boolean;
  canMerge: boolean;
  canSplit: boolean;
  canDeleteRow: boolean;
  canDeleteColumn: boolean;
  /** The table repeats its header rows. */
  headerOn: boolean;
  /** The header toggle applies: the selection reaches the table's top row, or the header is on (to turn it off). */
  canHeader: boolean;
}

export function menuState(t: TableTarget | null): TableMenuState {
  if (!t) return { inTable: false, canMerge: false, canSplit: false, canDeleteRow: false, canDeleteColumn: false, headerOn: false, canHeader: false };
  return {
    headerOn: t.headerRows > 0,
    canHeader: t.headerRows > 0 || t.rowRange.row === 0,
    inTable: true,
    canMerge: t.rect.rows * t.rect.cols > 1,
    canSplit: t.anchorMerged,
    canDeleteRow: t.rect.rows < t.rows,
    canDeleteColumn: t.rect.cols < t.cols,
  };
}
