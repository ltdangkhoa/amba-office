/**
 * The formula bar's and the function hint popup's contract with their host. The bar takes plain
 * props (the active cell's address and text, the edit session's flags, the coloured runs of a
 * formula being edited) and reports what the owner does as events, so the host's editor keeps the
 * one draft and every key rule. The hint popup draws a `FormulaHintListPort`: amba-office-render's
 * headless `createFormulaHintList`, mirrored into refs, fits it as it is.
 */
import type { ReadonlyValue, WritableValue } from "../find/cellFind";

/** One run of a formula being edited; a reference has its colour, other text none. */
export interface FormulaRun {
  text: string;
  color: string | null;
}

/** One function of the name list: its name and a short description. */
export interface FormulaHintItem {
  name: string;
  text: string;
}

/** One part of a function's signature; `current` marks the argument at the caret. */
export interface FormulaSigPart {
  text: string;
  current: boolean;
}

/** The argument hint: the signature cut into parts and the function's description. */
export interface FormulaArgHint {
  parts: FormulaSigPart[];
  text: string;
}

/** Where the popup goes, in viewport pixels: under the field that has the focus. */
export interface FormulaHintAnchor {
  left: number;
  top: number;
  /** The field's width; the popup is at least 240 px wide. */
  width: number;
}

/** The function list and the argument hint of a formula being typed. */
export interface FormulaHintListPort {
  /** The name list is shown. */
  open: ReadonlyValue<boolean>;
  items: ReadonlyValue<readonly FormulaHintItem[]>;
  /** The highlighted item; the mouse moves it. */
  index: WritableValue<number>;
  /** The argument hint, shown while the list is closed. */
  hint: ReadonlyValue<FormulaArgHint | null>;
  /** None while no field has the caret: nothing is drawn. */
  anchor: ReadonlyValue<FormulaHintAnchor | null>;
  /** Inserts the item at `i`; the host puts the caret after its `(`. */
  accept(i: number): unknown;
}

/** The defined names of a workbook, for the name box. */
export interface NameBoxPort {
  /** The name of just the selected cells; null for none: their address shows. */
  shown: ReadonlyValue<string | null>;
  /** The names that stand for cells, offered in a list. */
  names: ReadonlyValue<readonly string[]>;
  /** Goes to what was typed (a name, or a place that is no single cell) or gives the selected cells that name; false when it is neither. */
  go(text: string): boolean;
}

const MAX_COL = 16_384;
const MAX_ROW = 1_048_576;

/** `B12` / `$B$12` → `[col, row]`, 1-based, within a sheet's bounds; anything else is null. */
export function parseCellAddress(ref: string): [number, number] | null {
  const m = /^\$?([A-Za-z]{1,3})\$?(\d{1,7})$/.exec(ref.trim());
  if (!m) return null;
  let col = 0;
  for (const ch of m[1].toUpperCase()) col = col * 26 + (ch.charCodeAt(0) - 64);
  const row = Number(m[2]);
  if (col > MAX_COL || row < 1 || row > MAX_ROW) return null;
  return [col, row];
}
