/**
 * Table sizing in the Word page view: the column border under the pointer, the width a
 * drag or the "Column width" field writes, and the row height of "Row height". Pure functions;
 * `useWordTableSize` wires them to the page and the size dialog.
 *
 * Widths and heights are twips in the file (`w:gridCol`, `w:tcW`, `w:trHeight`); the fields take
 * centimetres.
 */
import type { DocxHeightRule, DocxTableEdit, DocxTableMap, DocxFragmentInfo } from "./types";
import { caretX } from "./caretNav";
import type { PageText } from "./pageText";
import { cellOfParagraph, type TableTarget } from "./tableTarget";

export const TWIPS_PER_CM = 1440 / 2.54;
/** The engine's limits (`amba-office` `docx/table_size.rs`). */
export const MIN_COL_TWIPS = 200;
export const MAX_COL_TWIPS = 31_000;
export const MAX_ROW_TWIPS = 31_680;

export const cmToTwips = (cm: number) => Math.round(cm * TWIPS_PER_CM);
/** Centimetres with two decimals. */
export const twipsToCm = (twips: number) => Math.round((twips / TWIPS_PER_CM) * 100) / 100;

/** A column border the pointer can grab: the border right of grid column `col` of a table. */
export interface ColumnBorder {
  /** The table's address (its index among the body's tables, or among its part's). */
  table: number;
  part?: string;
  col: number;
  page: number;
  /** A paragraph of a cell next to the border (the table's edit address is read from it). */
  paragraph: number;
  /** The border's page x, points. */
  x: number;
  /** The table's extent on the page, points (the guide's length). */
  y0: number;
  y1: number;
  /** The column's width in the file, twips. */
  twips: number;
}

/** The column border within `tol` points of page point (`x`, `y`) of `page`, or null. A cell's
 * right edge is the border right of its last grid column, its left edge the one right of the
 * column before it (the table's own left edge is not resizable). */
export function borderAt(tables: DocxTableMap[] | undefined, frags: DocxFragmentInfo[], page: number, x: number, y: number, tol: number): ColumnBorder | null {
  if (!tables?.length) return null;
  let best: { dist: number; border: ColumnBorder } | null = null;
  for (const f of frags) {
    const box = f.cell;
    if (!box || y < box.y - tol || y > box.y + box.h + tol) continue;
    const hit = cellOfParagraph(tables, f.paragraph);
    if (!hit) continue;
    const map = tables[hit.table];
    for (const [edge, col] of [
      [box.x + box.w, hit.cell.col + hit.cell.colSpan - 1],
      [box.x, hit.cell.col - 1],
    ] as const) {
      const dist = Math.abs(x - edge);
      const twips = map.grid?.[col];
      if (col < 0 || twips === undefined || dist > tol || (best && best.dist <= dist)) continue;
      best = { dist, border: { table: map.index ?? hit.table, ...(map.part ? { part: map.part } : {}), col, page, paragraph: f.paragraph, x: edge, y0: 0, y1: 0, twips } };
    }
  }
  if (!best) return null;
  const border = best.border;
  const extent = tableExtent(tables, frags, border);
  return extent ? { ...border, ...extent } : null;
}

/** Whether page point (`x`, `y`) is on a line of text, its number included, or within `tol` points beside it. */
export function onText(pt: PageText | null, x: number, y: number, tol: number): boolean {
  return !!pt?.lines.some((l) => {
    if (y < l.top || y > l.bottom) return false;
    const xs = [caretX(l, 0), caretX(l, l.chars.length), ...l.chars.flatMap((c) => [c.x0, c.x1])];
    if (l.label) xs.push(l.label.x0);
    return x >= Math.min(...xs) - tol && x <= Math.max(...xs) + tol;
  });
}

/** The vertical extent of the table of `border` on its page. */
function tableExtent(tables: DocxTableMap[], frags: DocxFragmentInfo[], border: ColumnBorder): { y0: number; y1: number } | null {
  let y0 = Infinity;
  let y1 = -Infinity;
  for (const f of frags) {
    const box = f.cell;
    const hit = box && cellOfParagraph(tables, f.paragraph);
    if (!box || !hit) continue;
    const map = tables[hit.table];
    if ((map.index ?? hit.table) !== border.table || map.part !== border.part) continue;
    y0 = Math.min(y0, box.y);
    y1 = Math.max(y1, box.y + box.h);
  }
  return y1 > y0 ? { y0, y1 } : null;
}

/** The width a drag of `dx` points writes: the column's width plus `dx`, within the limits. */
export function draggedWidth(twips: number, dx: number): number {
  return Math.min(MAX_COL_TWIPS, Math.max(MIN_COL_TWIPS, Math.round(twips + dx * 20)));
}

/** The `docx_table_edit` for a new width of a column. */
export const columnWidthEdit = (b: { table: number; col: number }, width: number): DocxTableEdit => ({ kind: "setColumnWidth", table: b.table, col: b.col, width });

/** The edit for the row height dialog: `cm` is ignored for `auto`; null when the number does not fit. */
export function rowHeightEdit(target: Pick<TableTarget, "table" | "rowRange">, rule: DocxHeightRule, cm: number): DocxTableEdit | null {
  const twips = rule === "auto" ? 0 : cmToTwips(cm);
  if (rule !== "auto" && !(twips >= 1 && twips <= MAX_ROW_TWIPS)) return null;
  return { kind: "setRowHeight", table: target.table, at: target.rowRange.row, count: target.rowRange.rows, rule, twips };
}

/** The size edit chosen for `from`, for the same cells at `now`. */
export function movedEdit(edit: DocxTableEdit, from: TableTarget, now: TableTarget): DocxTableEdit {
  if (edit.kind === "setColumnWidth") return { ...edit, table: now.table, col: edit.col + now.colRange.col - from.colRange.col };
  if (edit.kind === "setRowHeight") return { ...edit, table: now.table, at: edit.at + now.rowRange.row - from.rowRange.row };
  return edit;
}

/** The edit for the column width dialog; null when `cm` is outside the limits. */
export function columnWidthFromCm(target: Pick<TableTarget, "table" | "colRange">, cm: number): DocxTableEdit | null {
  const width = cmToTwips(cm);
  if (!(width >= MIN_COL_TWIPS && width <= MAX_COL_TWIPS)) return null;
  return columnWidthEdit({ table: target.table, col: target.colRange.col }, width);
}
