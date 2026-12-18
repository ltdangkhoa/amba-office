/**
 * The find and replace bars' contract with their host: Vue refs (or computeds) and calls over the
 * host's find and replace state, for example amba-office-render's headless `createCellFind` and
 * `createCellReplace` mirrored into refs. The bars draw them and send the user's input back.
 */

/** A value the bar reads. */
export interface ReadonlyValue<T> {
  readonly value: T;
}

/** A value the bar reads and writes (v-model). */
export interface WritableValue<T> {
  value: T;
}

export interface CellFindPort {
  query: WritableValue<string>;
  /** The matching cells; the bar only counts them. */
  matches: ReadonlyValue<readonly unknown[]>;
  /** The current match (0-based), or -1 before the first jump. */
  index: ReadonlyValue<number>;
  /** The count as shown (e.g. "20000+" when the host stopped at its cap). */
  total: ReadonlyValue<string | number>;
  /** The find box, for the host to focus and select. */
  input: WritableValue<HTMLInputElement | null>;
  /** Keys in the find box (Enter / Shift+Enter jump, Escape closes, the replace key opens the row). */
  onKey(e: KeyboardEvent): void;
  next(): unknown;
  prev(): unknown;
  close(): unknown;
}

export type ReplaceLookIn = "formulas" | "values";
export type ReplaceWithin = "sheet" | "workbook";

export interface CellReplacePort {
  open: ReadonlyValue<boolean>;
  show(): unknown;
  close(): unknown;
  replacement: WritableValue<string>;
  matchCase: WritableValue<boolean>;
  entireCell: WritableValue<boolean>;
  lookIn: WritableValue<ReplaceLookIn>;
  within: WritableValue<ReplaceWithin>;
  /** The last replace's outcome as text, or "". */
  status: ReadonlyValue<string>;
  /** Cells the query matches with the current options. */
  total: ReadonlyValue<number>;
  /** The replacement box. */
  input: WritableValue<HTMLInputElement | null>;
  replaceOne(): unknown;
  replaceAll(): unknown;
  /** Keys in the replacement box: Enter next, Shift+Enter previous, Esc closes (then `focusGrid`). */
  onKey(e: KeyboardEvent, focusGrid: () => void): void;
  /** A replace may write now (the file is editable and not busy). */
  canEdit(): boolean;
}
