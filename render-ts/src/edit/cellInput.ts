/**
 * Part of amba-office-render (the source of this module).
 *
 * A cell's editor text: what a cell editor shows when it opens, and what a copy of the cell
 * pastes back.
 */
import type { CellRef } from "../grid/cellSource.js";

/**
 * The text that, typed back, reproduces the cell: its formula, its number (a date, time or
 * percentage as Excel's editor shows it, from the tile's editor text), text or bool.
 */
export function inputOf(ref: CellRef | null): string {
  if (!ref) return "";
  const c = ref.cell;
  if (c.formula) return `=${c.formula}`;
  const v = c.value;
  switch (v.kind) {
    case "number":
      return c.edit ?? String(v.value);
    case "bool":
      return v.value ? "TRUE" : "FALSE";
    case "text":
    case "error":
      return v.value;
    default:
      return "";
  }
}
