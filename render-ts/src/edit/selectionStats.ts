/**
 * Part of amba-office-render (the source of this module).
 *
 * A selection stats bar's model: which stats show, the bar's texts, and the stats of the loaded
 * tiles. A host may read a workbook's stats elsewhere (the whole sheet, in the sheet's own
 * formats, as `SpreadsheetSelectionStats`); the tiles serve sheets without one and the moment
 * before it answers, capped, with "≈" when a cell they need is not loaded.
 */
import type { CellRef } from "../grid/cellSource.js";
import type { CellRect } from "../grid/geometry.js";
import type { SelectionGeometry } from "./selectionModel.js";

/** Stats of the selected areas as a host reads them over the whole sheet (wire format). A plain
 * interface, so a host's own declaration of the same shape stays assignable both ways. */
export interface SpreadsheetSelectionStats {
  count: number;
  numericCount: number;
  sum: number;
  average: number | null;
  min: number | null;
  max: number | null;
  texts: { sum: string; average: string; min: string; max: string };
  /** Every numeric cell shares one date format (Average, Min and Max are dates). */
  date: boolean;
  /** The host stopped at its cell cap. */
  partial: boolean;
}

/** Stats of one range over the whole sheet as the crate's `Document::sheet_stats` returns them
 * (JSON), with `tileStats`'s rules: hidden rows and columns left out, `count` of the cells with a
 * value, numbers only in the others; `average`, `min` and `max` are null without a number. */
export interface SpreadsheetRangeStats {
  sum: number;
  count: number;
  numericCount: number;
  average: number | null;
  min: number | null;
  max: number | null;
}

/** The part of the sheet's geometry the tile walk reads (a `SheetGeometry` fits). */
export type StatsGeometry = Pick<SelectionGeometry, "lastRow" | "lastCol" | "rows" | "cols">;

export type StatKey = "sum" | "average" | "count" | "numericCount" | "min" | "max";
export const STAT_KEYS: StatKey[] = ["sum", "average", "count", "numericCount", "min", "max"];
/** Shown until the owner picks: Excel's default (Average, Count, Sum) plus Min and Max. */
export const DEFAULT_STATS: StatKey[] = ["sum", "average", "count", "min", "max"];
/** Cells the tile walk visits at most. */
export const TILE_STAT_CELLS = 200_000;

export interface StatsResult extends SpreadsheetSelectionStats {
  /** Some selected cells were not read (tiles not loaded, a cap reached). */
  approx: boolean;
}

/** Cells of the ranges (an overlap counts twice, as in Excel). */
export function cellCount(rs: readonly CellRect[]): number {
  return rs.reduce((n, r) => n + (r.lastRow - r.firstRow + 1) * (r.lastCol - r.firstCol + 1), 0);
}

/** The stats the owner picked, read from storage; the default when absent or unreadable. */
export function readShown(raw: string | null | undefined): StatKey[] {
  if (!raw) return DEFAULT_STATS;
  try {
    const list = JSON.parse(raw);
    return Array.isArray(list) ? STAT_KEYS.filter((k) => list.includes(k)) : DEFAULT_STATS;
  } catch {
    return DEFAULT_STATS;
  }
}

/** A plain number (no sheet format known), with the signs cells have: those of Vietnamese, or of US English for every other language. */
export function plainNumber(n: number, locale: string): string {
  return new Intl.NumberFormat(/^vi/i.test(locale) ? "vi" : "en-US", { maximumFractionDigits: 10, useGrouping: true }).format(n);
}

/**
 * The stats of `rs` from the loaded tiles, ranges clipped to the sheet's data, hidden rows and
 * columns left out. Numbers show in the UI language's plain form (the tiles carry no format code).
 */
export function tileStats(
  geo: StatsGeometry,
  rs: readonly CellRect[],
  cell: { loaded: (row: number, col: number) => boolean; at: (row: number, col: number) => CellRef | null },
  locale: string,
  cap = TILE_STAT_CELLS,
): StatsResult {
  let count = 0;
  let numericCount = 0;
  let sum = 0;
  let min: number | null = null;
  let max: number | null = null;
  let approx = false;
  let visited = 0;
  outer: for (const r of rs) {
    const lastRow = Math.min(r.lastRow, geo.lastRow);
    const lastCol = Math.min(r.lastCol, geo.lastCol);
    for (let row = r.firstRow; row <= lastRow; row++) {
      if (geo.rows.hidden(row)) continue;
      for (let col = r.firstCol; col <= lastCol; col++) {
        if (++visited > cap) {
          approx = true;
          break outer;
        }
        if (geo.cols.hidden(col)) continue;
        if (!cell.loaded(row, col)) {
          approx = true;
          continue;
        }
        const v = cell.at(row, col)?.cell.value;
        if (!v || v.kind === "empty") continue;
        count++;
        if (v.kind === "number" && Number.isFinite(v.value)) {
          numericCount++;
          sum += v.value;
          min = min === null ? v.value : Math.min(min, v.value);
          max = max === null ? v.value : Math.max(max, v.value);
        }
      }
    }
  }
  const average = numericCount ? sum / numericCount : null;
  const text = (n: number | null) => (numericCount && n !== null ? plainNumber(n, locale) : "");
  return { count, numericCount, sum, average, min, max, texts: { sum: text(sum), average: text(average), min: text(min), max: text(max) }, date: false, partial: approx, approx };
}

/** The bar's text of stat `k`; null when it has nothing to show (no number for Sum and the like). */
export function statText(s: StatsResult, k: StatKey, locale: string): string | null {
  const mark = s.approx ? "≈" : "";
  if (k === "count") return mark + plainNumber(s.count, locale);
  if (k === "numericCount") return mark + plainNumber(s.numericCount, locale);
  if (!s.numericCount) return null;
  return mark + s.texts[k];
}
