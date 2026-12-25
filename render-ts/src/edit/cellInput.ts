/**
 * Part of amba-office-render (the source of this module).
 *
 * A cell's editor text: what a cell editor shows when it opens, and what a copy of the cell
 * pastes back.
 */
import type { CellRef } from "../grid/cellSource.js";

/** A number with a decimal point or comma, and one that typing reads as thousands in Vietnamese. */
const DECIMAL = /^[-+]?\d+[.,]\d+%?$/;
export const ONE_GROUP = /^-?[1-9]\d{0,2}[.,]\d{3}%?$/;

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

/**
 * What an editor that opened on `opened` writes for `value`, an edit of it. It showed a number with a
 * decimal point, so a point or a comma in the changed number is one too, also where typing reads it as
 * thousands (`12.345` and `12,345` in Vietnamese): such a number gets a zero more. Not for a text typed in place of it.
 */
export function editedInput(value: string, opened: string, locale: string): string {
  const v = value.trim();
  if (!/^vi/i.test(locale) || !ONE_GROUP.test(v) || !DECIMAL.test(opened) || ONE_GROUP.test(opened)) return value;
  return v.endsWith("%") ? `${v.slice(0, -1)}0%` : `${v}0`;
}

/**
 * Whether the cell shows `text`, by default its own, as a text: it has one, or is a text cell (`@`), whose
 * number has its plain digits as editor text. A change of it is no number.
 *
 * What a write under way shows is not read by the file yet, so the cell under it answers: a number with
 * its plain digits, or a text that looks like a number. A text cell with any other content is not known
 * as one until the write is done.
 */
export function staysText(ref: CellRef | null, text = inputOf(ref)): boolean {
  if (!ref || ref.cell.formula || inputOf(ref) !== text) return false;
  if (ref.was !== undefined) {
    const old = ref.was;
    return !!old && staysText(old) && (old.cell.value.kind === "number" || DECIMAL.test(inputOf(old).trim()));
  }
  const v = ref.cell.value;
  return v.kind === "text" || (v.kind === "number" && ref.cell.edit === String(v.value));
}
