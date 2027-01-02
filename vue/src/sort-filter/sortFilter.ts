/**
 * The sort and filter views' contract with their host: structural types for an AutoFilter (its
 * header buttons, the open column's popover and the calls that change it), the number, date and
 * text rule form's model, and the "Sort…" dialog. amba-office-render's headless `createAutoFilter`,
 * `filterRule` and `createSortRange`, mirrored into refs, satisfy them as they are.
 */
import type { ReadonlyValue } from "../find/cellFind";

/** A comparison of a custom filter (the spreadsheet XML `operator` names). */
export type CustomOp = "equal" | "notEqual" | "greaterThan" | "greaterThanOrEqual" | "lessThan" | "lessThanOrEqual";

/** One comparison against a number, a date serial or a text. */
export interface CustomCond {
  op: CustomOp;
  val: string;
}

/** A rule instead of a value list: one or two comparisons, top 10, or a dynamic bucket. */
export interface FilterRule {
  custom?: { and: boolean; conds: CustomCond[] };
  top10?: { top: boolean; percent: boolean; val: number; filterVal?: number };
  /** A date bucket relative to today (`thisMonth`, `Q1`, `M3`, …) or the average. */
  dynamic?: { type: string; val?: number; maxVal?: number };
}

/** Dates that pass beside the values: a year, a month of it, and so on down to a second. */
export interface FilterDateGroup {
  year: number;
  month?: number;
  day?: number;
  hour?: number;
  minute?: number;
  second?: number;
}

/** A day among the values of a filter column: `day` is `2026-10-03`, `text` what a cell with it shows. */
export interface FilterDay {
  day: string;
  text: string;
}

/** An icon of a conditional format: its set, such as `3Arrows`, and its number in it, from 0 for the lowest band. */
export interface FilterIcon {
  set: string;
  index: number;
}

/** One filtered column: the shown values that pass, `blank` for empty cells, or a rule. */
export interface FilterColumn extends FilterRule {
  col: number;
  values: string[];
  blank: boolean;
  /** The dates that pass too. */
  dates?: FilterDateGroup[];
  /** The colour of the fill (`cell`) or the text, as `FFEB9C` or `none`, instead of the values. */
  color?: { cell: boolean; color?: string };
  /** The icon of a conditional format, instead of the values. */
  icon?: FilterIcon;
  /** A criterion the editor does not change. */
  other: boolean;
}

/** What most filled cells of a column hold: it chooses the rule form. */
export type FilterColumnKind = "text" | "number" | "date";

/** The shown values of one filter column. */
export interface FilterValues {
  items: string[];
  /** The days of the cells that hold dates, the earliest first: the list shows them by year and month. */
  days?: FilterDay[];
  /** The colours of the fills and of the texts, as `FFEB9C` or `none`; empty when there is no choice. */
  fills?: string[];
  inks?: string[];
  /** The icons of conditional formats; empty when there is no choice. */
  icons?: FilterIcon[];
  blank: boolean;
  /** Only the first values are listed. */
  truncated: boolean;
  kind?: FilterColumnKind;
}

/** A box in the grid overlay's pixels. */
export interface FilterBox {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** The ▾ button of one header cell. */
export interface FilterButton {
  /** 0-based column. */
  col: number;
  /** The header cell's box. */
  box: FilterBox;
  /** The column filters (a funnel). */
  filtered: boolean;
  /** The table whose own filter it is; none for the sheet's filter. */
  table?: string;
  /** Unique per filter and column. */
  key: string;
}

/** The open popover of one column. */
export interface FilterPopoverState {
  col: number;
  key: string;
  box: FilterBox;
  /** Null while the values load. */
  values: FilterValues | null;
  /** The values ticked when it opened. */
  checked: string[];
  /** The days ticked when it opened, as `2026-10-03`. */
  checkedDays?: string[];
  blankChecked: boolean;
  /** The column has a criterion the editor does not change (shown as a note). */
  other: boolean;
  /** The column filters now (Clear is offered). */
  filtered: boolean;
  /** The column's filter, if it has one (the rule form starts from its rule). */
  column: FilterColumn | null;
}

export type FilterRuleKind = FilterColumnKind;

/** A comparison with a part of a text. */
export type FilterTextOp = "beginsWith" | "notBeginsWith" | "endsWith" | "notEndsWith" | "contains" | "notContains";

/** One condition of the rule form: no operator (`""`) leaves the second one out. */
export interface FilterCondDraft {
  op: CustomOp | FilterTextOp | "";
  val: string;
}

/** The rule form's state. */
export interface FilterRuleDraft {
  /** `custom`, `between` (the values of the two conditions are its ends), `top10`, or a dynamic filter type (`aboveAverage`, `thisMonth`, `Q1`, …). */
  mode: string;
  and: boolean;
  conds: [FilterCondDraft, FilterCondDraft];
  top: boolean;
  percent: boolean;
  n: string;
}

/** The package's message keys of the rule form's operators and modes. */
export type FilterRuleLabel =
  | "filter_op_eq"
  | "filter_op_ne"
  | "filter_op_gt"
  | "filter_op_gte"
  | "filter_op_lt"
  | "filter_op_lte"
  | "filter_op_date_eq"
  | "filter_op_date_ne"
  | "filter_op_date_after"
  | "filter_op_date_on_after"
  | "filter_op_date_before"
  | "filter_op_date_on_before"
  | "filter_op_begins"
  | "filter_op_not_begins"
  | "filter_op_ends"
  | "filter_op_not_ends"
  | "filter_op_contains"
  | "filter_op_not_contains"
  | "filter_mode_custom"
  | "filter_mode_between"
  | "filter_mode_top10"
  | "filter_dyn_above_average"
  | "filter_dyn_below_average"
  | "filter_dyn_today"
  | "filter_dyn_yesterday"
  | "filter_dyn_tomorrow"
  | "filter_dyn_this_week"
  | "filter_dyn_last_week"
  | "filter_dyn_this_month"
  | "filter_dyn_last_month"
  | "filter_dyn_next_month"
  | "filter_dyn_this_quarter"
  | "filter_dyn_last_quarter"
  | "filter_dyn_this_year"
  | "filter_dyn_last_year"
  | "filter_dyn_year_to_date"
  | "filter_dyn_quarter"
  | "filter_dyn_month";

/**
 * A label key as a model names it: the package key (`filter_op_eq`), or the same key with a
 * `canvas_` prefix, as amba-office-render's `FILTER_*_OPS` / `FILTER_*_MODES` name them
 * (`canvas_filter_op_eq` → `filter_op_eq`, `canvas_filter_dyn_month` → `filter_dyn_month`). The
 * package draws its own string for either; `filter_dyn_quarter` and `filter_dyn_month` take `{n}`.
 */
export type FilterRuleLabelKey = FilterRuleLabel | `canvas_${FilterRuleLabel}`;

/** The package message key of a model's label key. */
export const ruleLabel = (key: FilterRuleLabelKey): FilterRuleLabel => key.replace(/^canvas_/, "") as FilterRuleLabel;

/** A mode of the rule form (custom, top 10, or a dynamic bucket). */
export interface FilterModeOption {
  mode: string;
  key: FilterRuleLabelKey;
  params?: Record<string, number>;
}

/** An operator of a condition. */
export interface FilterOpOption {
  op: CustomOp | FilterTextOp;
  key: FilterRuleLabelKey;
}

/**
 * The rule form's model: the draft read from a column's rule, the rule a draft writes (null while
 * it is incomplete), and the modes and operators offered per kind. amba-office-render's
 * `filterRuleDraft`, `filterRuleOf` and `FILTER_NUMBER/DATE_MODES/OPS` fill it as they are.
 */
export interface FilterRuleModel {
  draft(kind: FilterRuleKind, column?: FilterColumn | null): FilterRuleDraft;
  ruleOf(kind: FilterRuleKind, draft: FilterRuleDraft): FilterRule | null;
  numberModes: readonly FilterModeOption[];
  dateModes: readonly FilterModeOption[];
  numberOps: readonly FilterOpOption[];
  dateOps: readonly FilterOpOption[];
  /** The comparisons of a text column; without them it offers no rule form. */
  textOps?: readonly FilterOpOption[];
}

/** The AutoFilter the layer draws: its buttons, the open popover and the calls that change it. */
export interface AutoFilterPort {
  buttons: ReadonlyValue<readonly FilterButton[]>;
  popover: ReadonlyValue<FilterPopoverState | null>;
  /** Opens the popover of `b` (closes it when it is already open there). */
  openFor(b: FilterButton): unknown;
  close(): unknown;
  /** OK: `values`, the days of `days` (and blanks) pass; every value ticked (`all`) clears the column. */
  apply(values: string[], blank: boolean, all: boolean, days?: string[]): unknown;
  /** The rule form's OK. */
  applyRule(rule: FilterRule): unknown;
  /** Rows pass by a colour of `values.fills` (`cell`) or `values.inks`; without it no colours are offered. */
  applyColor?(cell: boolean, color: string): unknown;
  /** Rows pass by an icon of `values.icons`. Without it or `drawIcon` no icons are offered. */
  applyIcon?(icon: FilterIcon): unknown;
  /** Draws the icon as a cell shows it, `size` pixels high and wide. */
  drawIcon?(canvas: HTMLCanvasElement, icon: FilterIcon, size: number): void;
  /** Clears the open column's filter. */
  clear(): unknown;
  /** A→Z / Z→A over the filter's rows by the open column. */
  sortBy(descending: boolean): unknown;
  /** The rule form's model; without it the popover offers no rule form. */
  rules?: FilterRuleModel;
}

/** A 0-based inclusive sheet range. */
export interface SortRange {
  firstRow: number;
  lastRow: number;
  firstCol: number;
  lastCol: number;
}

/** The open "Sort…" dialog: the block, its starting choices and each column's first-row text. */
export interface SortDialogState {
  range: SortRange;
  keyCol: number;
  descending: boolean;
  header: boolean;
  headers: string[];
  /** How many columns the sort may go by; left out: 1. */
  maxKeys?: number;
}

/** The colour of a fill (`cell`) or of a text: `FFEB9C`, or `none`. */
export interface SortByColor {
  cell: boolean;
  color: string;
}

/** A further column to sort by. */
export interface SortLevel {
  col: number;
  /** Largest first; with a `color`, its rows last. */
  descending: boolean;
  /** The column goes by this colour instead of its values. */
  color?: SortByColor;
}

/** The user's choices in the dialog. */
export interface SortChoice {
  keyCol: number;
  descending: boolean;
  /** `keyCol` goes by this colour instead of its values. */
  color?: SortByColor;
  /** The further columns, when there are any: rows equal in `keyCol` go by the first of them, and so on. */
  then?: SortLevel[];
  header: boolean;
}

/** The "Sort…" dialog the view draws (it is mounted while `dialog` is set). */
export interface SortDialogPort {
  dialog: ReadonlyValue<SortDialogState | null>;
  /** The colours of the fills and of the texts a column offers, as `FFEB9C` or `none`; without it, or with null, none are offered. */
  colors?(col: number, header: boolean): Promise<{ fills: string[]; inks: string[] } | null>;
  confirm(choice: SortChoice): unknown;
  cancel(): unknown;
}

/** Column letters of a 1-based column number: 1 → A, 27 → AA. */
export function colLetters(col: number): string {
  let out = "";
  let c = col;
  while (c > 0) {
    const rem = (c - 1) % 26;
    out = String.fromCharCode(65 + rem) + out;
    c = Math.floor((c - 1) / 26);
  }
  return out;
}
