/**
 * Types of the pivot views: the PivotTable Fields panel and the "Create pivot" dialog. They
 * mirror amba-office-render's headless pivot controllers (`createPivotFields`,
 * `pivotFieldModel`, `createPivotCreate`) structurally, so a host passes those as they are; only
 * the `amba-office-vue/sheet` entry imports amba-office-render.
 *
 * The package owns the labels. The views' keys are the render-era `canvas_pivot_*` keys
 * without the `canvas_` prefix: `canvas_pivot_zone_rows` → `pivot_zone_rows`,
 * `canvas_pivot_agg_sum` → `pivot_agg_sum`, and so on (`pivot_cancel` is the dialog's Cancel).
 */
import type { ReadonlyValue } from "../find/cellFind";
import { colLetters } from "../sort-filter/sortFilter";

/** The four areas of the panel, in Excel's order: Filters, Columns, Rows, Values. */
export type PivotZone = "filters" | "cols" | "rows" | "values";
/** A value field's aggregate. */
export type PivotAggName = "sum" | "count" | "average" | "min" | "max";
/** A source field's kind; `group` marks a grouping field Excel added. */
export type PivotFieldKind = "text" | "number" | "date" | "group";
/** The report layout. */
export type PivotLayout = "compact" | "outline" | "tabular";

/** A row or column field and its grouping (`years`, `quarters`, `months`, `range:<step>`), or null. */
export interface PivotAxis {
  field: string;
  group: string | null;
}

/** A value field: its column, aggregate (a name the panel does not know is shown as is) and number format. */
export interface PivotValue {
  field: string;
  agg: PivotAggName | string;
  name?: string;
  format: string | null;
}

/** The panel's working state: the four areas, the layout and the grand totals. */
export interface PivotFieldState {
  filters: string[];
  cols: PivotAxis[];
  rows: PivotAxis[];
  values: PivotValue[];
  layout: PivotLayout;
  totals: boolean;
}

/** A chip: its area and position. */
export interface PivotChipAt {
  zone: PivotZone;
  index: number;
}

/** What the panel reads of the saved pivot: its name, its source fields, and a notice that locks the panel. */
export interface PivotFieldsSaved {
  name: string;
  fields: ReadonlyArray<{ name: string; kind: PivotFieldKind }>;
  /** Set when the host cannot edit this pivot: shown, and the panel is read-only. */
  notice?: string | null;
}

/**
 * The moves the panel makes on its state; each returns a new state. amba-office-render's
 * `pivotFieldModel` fills it as it is.
 */
export interface PivotFieldModel {
  /** The areas in the order the panel shows them. */
  readonly ZONES: readonly PivotZone[];
  /** The aggregates a value's menu offers. */
  readonly AGGS: readonly PivotAggName[];
  /** The field name of a chip. */
  chipField(s: PivotFieldState, at: PivotChipAt): string | undefined;
  /** Whether a field sits in any area (the field list's checkbox). */
  isUsed(s: PivotFieldState, field: string): boolean;
  /** The checkbox: on adds the field to its default area, off removes it everywhere. */
  toggleField(s: PivotFieldState, field: string, kind: PivotFieldKind, on: boolean): PivotFieldState;
  /** Puts a field from the list at `to`. */
  addTo(s: PivotFieldState, field: string, to: PivotChipAt, kind?: PivotFieldKind): PivotFieldState;
  removeAt(s: PivotFieldState, at: PivotChipAt): PivotFieldState;
  /** Moves a chip to `to` (an index in the target area before the move). */
  moveChip(s: PivotFieldState, from: PivotChipAt, to: PivotChipAt, kind?: PivotFieldKind): PivotFieldState;
  /** One step left or right within an area (arrow keys). */
  nudge(s: PivotFieldState, at: PivotChipAt, delta: -1 | 1): PivotFieldState;
  setAgg(s: PivotFieldState, index: number, agg: PivotAggName): PivotFieldState;
  setFormat(s: PivotFieldState, index: number, format: string | null): PivotFieldState;
  /** Sets or clears (`null`) the grouping of a row or column chip. */
  setGroup(s: PivotFieldState, at: PivotChipAt, group: string | null): PivotFieldState;
}

/**
 * The field panel's host: the saved pivot and the working state (set while the panel is
 * open), "defer layout update", and the calls that change them. The host writes a change after
 * its own pause, or holds it while deferred until `apply`.
 */
export interface PivotFieldsPort {
  saved: ReadonlyValue<PivotFieldsSaved | null>;
  state: ReadonlyValue<PivotFieldState | null>;
  deferred: ReadonlyValue<boolean>;
  /** Applies one move to the working state. */
  change(fn: (s: PivotFieldState) => PivotFieldState): unknown;
  /** Writes the pending state now ("Update", and on close). */
  apply(): unknown;
  close(): unknown;
  setDeferred(on: boolean): unknown;
  model: PivotFieldModel;
}

/** A 0-based inclusive sheet range. */
export interface PivotRange {
  firstRow: number;
  lastRow: number;
  firstCol: number;
  lastCol: number;
}

/** The open "Create pivot" dialog: the planned source block and its header names. */
export interface PivotCreateDialogState {
  sheet?: string;
  range: PivotRange;
  headers: readonly string[];
}

/** The date grouping of the first row field; "" for none. */
export type PivotDateGroup = "" | "years" | "quarters" | "months";

/** The dialog's choices. `at` is a cell of the current sheet, or null for a new sheet. */
export interface PivotChoice {
  rows: string[];
  group: PivotDateGroup;
  cols: string[];
  /** One value column or several, each with `agg`. */
  value: string | string[];
  agg: PivotAggName;
  filters: string[];
  at: string | null;
}

/** The create dialog's host: the open dialog and its OK / Cancel. */
export interface PivotCreatePort {
  dialog: ReadonlyValue<PivotCreateDialogState | null>;
  confirm(choice: PivotChoice): unknown;
  cancel(): unknown;
}

/** `B2:E40` of a 0-based block (always two corners, even for one cell). */
export function pivotRangeA1(r: PivotRange): string {
  return `${colLetters(r.firstCol + 1)}${r.firstRow + 1}:${colLetters(r.lastCol + 1)}${r.lastRow + 1}`;
}
