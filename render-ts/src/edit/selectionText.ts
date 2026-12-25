/**
 * Part of amba-office-render (the source of this module).
 *
 * A grid's selection as a place and as text: the cell target a host reports for it (its sheet
 * and A1 ranges) and the selected values as TSV, read from the tiles already loaded and capped
 * for a context menu.
 */
import type { CellRef } from "../grid/cellSource.js";
import type { CellRect } from "../grid/geometry.js";
import { cellText } from "../grid/paintText.js";
import { rangeA1 } from "../grid/sheetLayout.js";
import { numbersOf, plainNumberText, type OfficeLocale } from "./numberLocale.js";
import type { StatsGeometry } from "./selectionStats.js";
import { clampToUsed } from "./selectionModel.js";

export { rangeA1 };

/** A cell or range of a sheet as a reference target: `range` is `B12`, `B12:D20` or several
 * ranges joined by commas (`A1:B3,D5`); no `sheet` for a sheetless CSV. */
export interface CellTarget {
  kind: "cell";
  sheet?: string;
  range: string;
}

/** Caps of the selection's text: 10,000 cells, 256 KB. */
export const TEXT_MAX_CELLS = 10_000;
export const TEXT_MAX_BYTES = 256 * 1024;

/** `A1:B3,D5`: every range of a ⌘-click selection, in the order picked. */
export function rangesA1(rs: readonly CellRect[]): string {
  return rs.map(rangeA1).join(",");
}

/** The place of a selection: with the sheet (none for a sheetless CSV), the ranges normalized. */
export function placeOf(sheet: string | null, r: CellRect | readonly CellRect[]): CellTarget {
  const range = Array.isArray(r) ? rangesA1(r) : rangeA1(r as CellRect);
  return sheet === null ? { kind: "cell", range } : { kind: "cell", sheet, range };
}

/**
 * Whether Excel copies the ranges `rs` as one block: they share the same rows (side by side,
 * columns in sheet order) or the same columns (stacked, rows in sheet order). The block's rows
 * and columns, or null ("This action won't work on multiple selections").
 */
export function multiCopyBlock(rs: readonly CellRect[]): { rows: number[]; cols: number[] } | null {
  const span = (a: number, b: number) => Array.from({ length: b - a + 1 }, (_, i) => a + i);
  const union = (parts: number[][]) => [...new Set(parts.flat())].sort((a, b) => a - b);
  const [f] = rs;
  if (!f) return null;
  if (rs.every((r) => r.firstRow === f.firstRow && r.lastRow === f.lastRow)) return { rows: span(f.firstRow, f.lastRow), cols: union(rs.map((r) => span(r.firstCol, r.lastCol))) };
  if (rs.every((r) => r.firstCol === f.firstCol && r.lastCol === f.lastCol)) return { rows: union(rs.map((r) => span(r.firstRow, r.lastRow))), cols: span(f.firstCol, f.lastCol) };
  return null;
}

function utf8Bytes(s: string): number {
  let n = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c < 0x80) n += 1;
    else if (c < 0x800) n += 2;
    else if (c >= 0xd800 && c < 0xdc00) {
      n += 4;
      i++;
    } else n += 3;
  }
  return n;
}

const oneLine = (s: string) => s.replace(/[\t\r\n]+/g, " ");

/**
 * The displayed (formatted) values of `r` as TSV, rows and columns hidden in the sheet left
 * out. Only loaded tiles are read: a cell whose tile is not loaded is empty and marks the
 * text truncated, as does reaching `TEXT_MAX_CELLS` cells or `TEXT_MAX_BYTES` bytes (the text
 * then holds the whole rows before the cap).
 */
export function selectionTsv(
  geo: StatsGeometry,
  r: CellRect,
  cell: { loaded: (row: number, col: number) => boolean; at: (row: number, col: number) => CellRef | null },
): { text: string; truncated: boolean } {
  // Whole rows / columns copy up to the used range's end, as Excel does.
  const used = clampToUsed(r, geo);
  if (!used) return { text: "", truncated: false };
  r = used;
  const cols: number[] = [];
  for (let col = r.firstCol; col <= r.lastCol && cols.length < TEXT_MAX_CELLS; col++) if (!geo.cols.hidden(col)) cols.push(col);
  const lines: string[] = [];
  let cells = 0;
  let bytes = 0;
  let truncated = cols.length === TEXT_MAX_CELLS && r.lastCol - r.firstCol + 1 > TEXT_MAX_CELLS;
  for (let row = r.firstRow; row <= r.lastRow; row++) {
    if (geo.rows.hidden(row)) continue;
    if (cells + cols.length > TEXT_MAX_CELLS) {
      truncated = true;
      break;
    }
    cells += cols.length;
    const parts = cols.map((col) => {
      if (!cell.loaded(row, col)) {
        truncated = true;
        return "";
      }
      const ref = cell.at(row, col);
      return ref ? oneLine(cellText(ref)) : "";
    });
    const line = parts.join("\t");
    const size = utf8Bytes(line) + (lines.length ? 1 : 0);
    if (bytes + size > TEXT_MAX_BYTES) {
      truncated = true;
      break;
    }
    bytes += size;
    lines.push(line);
  }
  return { text: lines.join("\n"), truncated };
}

/** `selectionTsv` of every range, the blocks separated by an empty line. */
export function selectionsTsv(
  geo: StatsGeometry,
  rs: readonly CellRect[],
  cell: { loaded: (row: number, col: number) => boolean; at: (row: number, col: number) => CellRef | null },
): { text: string; truncated: boolean } {
  const parts = rs.map((r) => selectionTsv(geo, r, cell));
  return { text: parts.map((p) => p.text).join("\n\n"), truncated: parts.some((p) => p.truncated) };
}

/** A cell's value without its number format ("Copy values only"), a number with the signs of `locale`. */
export function rawValue(ref: CellRef | null, locale: OfficeLocale = "en"): string {
  if (!ref) return "";
  const v = ref.cell.value;
  switch (v.kind) {
    case "empty":
      return "";
    case "number":
      return plainNumberText(v.value, numbersOf(locale));
    case "bool":
      return v.value ? "TRUE" : "FALSE";
    default:
      return oneLine(v.value);
  }
}

/** Whether (row, col) lies in `r`. */
export function rectHas(r: CellRect, row: number, col: number): boolean {
  return row >= r.firstRow && row <= r.lastRow && col >= r.firstCol && col <= r.lastCol;
}
