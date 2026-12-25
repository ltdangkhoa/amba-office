/**
 * Part of amba-office-render (the source of this module).
 *
 * Wire-format types of a paste: what a host sends to its paste command (the crate's engine
 * `style` object, snake_case keys as in Rust). Plain interfaces, so a host's own declarations
 * of the same shapes stay assignable both ways.
 */

/** A border line of a pasted format. */
import type { NumberLocale } from "./numberLocale.js";

export interface PasteBorderLine {
  style: string;
  color?: string;
}

/** A pasted cell format (the engine's `style` object; snake_case keys as in Rust). */
export interface PasteStyle {
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  font?: string;
  size?: number;
  font_color?: string;
  fill?: string;
  num_format?: string;
  align?: string;
  valign?: string;
  wrap?: boolean;
  border?: { left?: PasteBorderLine; right?: PasteBorderLine; top?: PasteBorderLine; bottom?: PasteBorderLine };
}

/** One pasted cell, 0-based. `value` is read as typed, but a number the copied cell has comes as `raw` too and is written as it is; `from` shifts the grid's own formulas. */
export interface SpreadsheetPasteCell {
  row: number;
  col: number;
  value: string;
  raw?: number;
  style?: PasteStyle;
  /** A cell of the same file whose format this cell takes (`'Sheet'!B2`). */
  styleFrom?: string;
  /** `[row, col]` the formula was copied from. */
  from?: [number, number];
  /** The signs `value` is written with, when they are not those of the grid any more (`SpreadsheetCellInput.numbers`). */
  numbers?: NumberLocale;
}

/** A rectangle of cells, 0-based and inclusive. */
export interface SpreadsheetArea {
  firstRow: number;
  firstCol: number;
  lastRow: number;
  lastCol: number;
}
