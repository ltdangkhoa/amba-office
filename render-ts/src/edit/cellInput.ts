/**
 * Part of amba-office-render (the source of this module).
 *
 * A cell's editor text: what a cell editor shows when it opens, and what a copy of the cell
 * pastes back.
 */
import type { CellRef } from "../grid/cellSource.js";

/**
 * The text that, typed back, reproduces the cell: its formula, its number (a date, time or
 * percentage as Excel's editor shows it, and any number with the decimal sign of the person, from the
 * tile's editor text), text or bool.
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

/**
 * What an editor writes for `value`: the text as it stands. An editor shows a number with the decimal
 * sign of the person, and that sign is read as nothing else.
 * @deprecated since 0.5: it gives `value` back.
 */
export const editedInput = (value: string, _opened?: string, _locale?: string): string => value;
