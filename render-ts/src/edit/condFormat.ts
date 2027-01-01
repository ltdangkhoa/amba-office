/**
 * Conditional formats of a sheet, headless: the rules in the order in which they count, and their
 * changes (a new rule, another range, test, look or place, one rule gone, or those of the selection or the
 * sheet). Each change is one owner write (`transport.editCondFormats`) with one undo step.
 *
 * Values and formulas are as a person types them (`1,5`, `text`, `=B1*2`); the host reads them.
 */
import { busyNow } from "./busyNow.js";
import type { EditWriter } from "./pasteFlow.js";
import { placeHolds, writePlace, type WritePlace } from "./writePlace.js";

/** The comparisons of a cell with one or two values. */
export const COND_OPERATORS = ["greaterThan", "lessThan", "greaterThanOrEqual", "lessThanOrEqual", "equal", "notEqual", "between", "notBetween"] as const;
export type CondOperator = (typeof COND_OPERATORS)[number];
/** The tests of a text, without regard to case. */
export const COND_TEXT_OPERATORS = ["containsText", "notContains", "beginsWith", "endsWith"] as const;
export type CondTextOperator = (typeof COND_TEXT_OPERATORS)[number];
/** The periods of a date, seen from today. */
export const COND_PERIODS = ["yesterday", "today", "tomorrow", "last7Days", "lastWeek", "thisWeek", "nextWeek", "lastMonth", "thisMonth", "nextMonth"] as const;
export type CondPeriod = (typeof COND_PERIODS)[number];
/** What a threshold is measured by. */
export const COND_POINT_KINDS = ["min", "max", "num", "percent", "percentile", "formula"] as const;
export type CondPointKind = (typeof COND_POINT_KINDS)[number];

export interface CondPoint {
  kind: CondPointKind;
  /** The value as typed; empty for `min` and `max`. */
  val: string;
  /** An icon counts from the value on (true) or above it. */
  gte: boolean;
}
/** A colour as a rule holds it: `rgb` is `0xRRGGBBAA`. */
export interface CondColor {
  rgb: number | null;
  theme: number | null;
  indexed: number | null;
  tint: number;
}
/** A colour scale, data bar or icon set. */
export interface CondScale {
  cfvos: CondPoint[];
  colors: CondColor[];
  iconSet: string;
  reverse: boolean;
  /** The value shows beside the bar or icon. */
  showValue: boolean;
  /** Shortest and longest bar, percent of the cell. */
  length: [number, number];
}
/** What a rule tests. */
export type CondKind =
  | { type: "cellIs"; operator: CondOperator; formulas: string[] }
  | { type: "expression"; formula: string }
  | { type: "text"; operator: CondTextOperator; text: string }
  | { type: "blanks"; blank: boolean }
  | { type: "errors"; error: boolean }
  | { type: "timePeriod"; period: CondPeriod }
  | { type: "duplicates"; unique: boolean }
  | { type: "top10"; rank: number; percent: boolean; bottom: boolean }
  | { type: "aboveAverage"; above: boolean; equal: boolean; std_dev: number }
  | { type: "colorScale" | "dataBar" | "iconSet"; scale: CondScale }
  | { type: "other"; rule_type: string };

/** The look where a rule applies; colours are `RRGGBB`. */
export interface CondStyle {
  fill: string | null;
  fontColor: string | null;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  strike: boolean;
}
/** Where a rule is in this version of the file. */
export interface CondPlace {
  block: number;
  rule: number;
}
export interface CondRule {
  at: CondPlace;
  /** Areas in A1 form, separated by spaces. */
  range: string;
  kind: CondKind;
  style: CondStyle | null;
  stopIfTrue: boolean;
  /** Whether the grid draws it; one that it cannot decide stays in the file all the same. */
  shown: boolean;
}

export type CondFormatChange =
  | { change: "add"; range: string; rule: CondKind; style?: CondStyle; stopIfTrue: boolean }
  | { change: "set"; at: CondPlace; range?: string; rule?: CondKind; style?: CondStyle; stopIfTrue?: boolean }
  | { change: "delete"; at: CondPlace }
  | { change: "clear"; range?: string }
  | { change: "order"; order: CondPlace[] };

/** Whether a rule of this kind paints by itself and has no look. */
export const paintsItself = (k: CondKind) => k.type === "colorScale" || k.type === "dataBar" || k.type === "iconSet";

/** The colour `RRGGBB` as a rule holds it. */
export const condColor = (hex: string): CondColor => ({ rgb: parseInt(`${hex}FF`, 16), theme: null, indexed: null, tint: 0 });
/** The colour of a rule as `RRGGBB`. */
export const condHex = (c: CondColor | undefined): string => (c?.rgb == null ? "FFFFFF" : (c.rgb >>> 8).toString(16).padStart(6, "0").toUpperCase());

export interface CondFormatTransport {
  /** The rules of `sheet`, the first to count first. */
  condFormats(sheet: string): Promise<CondRule[]>;
  editCondFormats(sheet: string, change: CondFormatChange, baseVersion: string): Promise<{ fileVersion: string; revisionId: string | null }>;
  revertOwnerEdit(revisionId: string, baseVersion: string): Promise<{ fileVersion: string; revisionId: string }>;
}

export interface CondFormatOptions {
  transport: CondFormatTransport;
  writer: EditWriter;
  sheetName: () => string | undefined;
  /** What the file is now (`WritePlaceOptions.fileMark`). */
  fileMark?: () => string;
  editable: () => boolean;
  /** Read-only for now (another writer at work, a refused write's pause). */
  readOnly: () => boolean;
  /** A cell editor is open. */
  editing: () => boolean;
  saving: () => boolean;
  notify: (key: "canvas_edit_busy_notice" | "canvas_edit_conflict") => void;
}

export function createCondFormat(o: CondFormatOptions) {
  const canEdit = () => o.editable() && !o.readOnly() && !o.editing();

  /** Writes `change` on the sheet of `at`, when the file is still as it was then; true when written. */
  async function run(change: CondFormatChange, at: WritePlace = writePlace(o)): Promise<boolean> {
    if (!placeHolds(o, at)) {
      o.notify("canvas_edit_conflict");
      return false;
    }
    const sheet = at.sheet;
    if (!sheet || !canEdit() || o.saving()) {
      if (sheet || busyNow(o)) o.notify("canvas_edit_busy_notice");
      return false;
    }
    const send = () => o.writer.send((base) => o.transport.editCondFormats(sheet, change, base));
    const done = await send();
    if (!done) return false;
    let revision = done.revisionId;
    if (revision) {
      o.writer.record({
        sheet,
        cells: [],
        replay: async (side) => {
          if (side === "before") {
            const id = revision;
            return !!(id && (await o.writer.send((base) => o.transport.revertOwnerEdit(id, base))));
          }
          const again = await send();
          if (again) revision = again.revisionId;
          return !!again;
        },
      });
    }
    return true;
  }

  return { canEdit, here: () => writePlace(o), read: (sheet: string) => o.transport.condFormats(sheet), run };
}

export type CondFormatEdit = ReturnType<typeof createCondFormat>;
