/**
 * The number and date rule form of a filter column, as pure state: a draft read from the
 * column's current rule, and the rule it writes back (`customFilters`, `top10` or
 * `dynamicFilter`). Dates are typed as `yyyy-mm-dd` and written as serial numbers (1900 date
 * system), as Excel stores them. Labels are keys for the host to translate.
 */
import { numbersOf, plainNumberText, readTyped, type OfficeLocale } from "./numberLocale.js";
import type { CustomOp, FilterColumn, FilterRule } from "./editTransport.js";

/** The labels' keys of the form's operators and modes (`canvas_filter_dyn_quarter`/`_month` take `{ n }`). */
export type FilterRuleLabelKey =
  | "canvas_filter_op_eq"
  | "canvas_filter_op_ne"
  | "canvas_filter_op_gt"
  | "canvas_filter_op_gte"
  | "canvas_filter_op_lt"
  | "canvas_filter_op_lte"
  | "canvas_filter_op_date_eq"
  | "canvas_filter_op_date_ne"
  | "canvas_filter_op_date_after"
  | "canvas_filter_op_date_on_after"
  | "canvas_filter_op_date_before"
  | "canvas_filter_op_date_on_before"
  | "canvas_filter_mode_custom"
  | "canvas_filter_mode_top10"
  | "canvas_filter_dyn_above_average"
  | "canvas_filter_dyn_below_average"
  | "canvas_filter_dyn_today"
  | "canvas_filter_dyn_yesterday"
  | "canvas_filter_dyn_tomorrow"
  | "canvas_filter_dyn_this_week"
  | "canvas_filter_dyn_last_week"
  | "canvas_filter_dyn_this_month"
  | "canvas_filter_dyn_last_month"
  | "canvas_filter_dyn_next_month"
  | "canvas_filter_dyn_this_quarter"
  | "canvas_filter_dyn_last_quarter"
  | "canvas_filter_dyn_this_year"
  | "canvas_filter_dyn_last_year"
  | "canvas_filter_dyn_year_to_date"
  | "canvas_filter_dyn_quarter"
  | "canvas_filter_dyn_month";

export type FilterRuleKind = "number" | "date";

/** One condition of the form: no operator (`""`) leaves the second one out. */
export interface FilterCondDraft {
  op: CustomOp | "";
  val: string;
}

export interface FilterRuleDraft {
  /** `custom`, `top10`, or a dynamic filter type (`aboveAverage`, `thisMonth`, `Q1`, …). */
  mode: string;
  and: boolean;
  conds: [FilterCondDraft, FilterCondDraft];
  top: boolean;
  percent: boolean;
  n: string;
}

export const FILTER_NUMBER_OPS: { op: CustomOp; key: FilterRuleLabelKey }[] = [
  { op: "equal", key: "canvas_filter_op_eq" },
  { op: "notEqual", key: "canvas_filter_op_ne" },
  { op: "greaterThan", key: "canvas_filter_op_gt" },
  { op: "greaterThanOrEqual", key: "canvas_filter_op_gte" },
  { op: "lessThan", key: "canvas_filter_op_lt" },
  { op: "lessThanOrEqual", key: "canvas_filter_op_lte" },
];

export const FILTER_DATE_OPS: { op: CustomOp; key: FilterRuleLabelKey }[] = [
  { op: "equal", key: "canvas_filter_op_date_eq" },
  { op: "notEqual", key: "canvas_filter_op_date_ne" },
  { op: "greaterThan", key: "canvas_filter_op_date_after" },
  { op: "greaterThanOrEqual", key: "canvas_filter_op_date_on_after" },
  { op: "lessThan", key: "canvas_filter_op_date_before" },
  { op: "lessThanOrEqual", key: "canvas_filter_op_date_on_before" },
];

export interface FilterModeOption {
  mode: string;
  key: FilterRuleLabelKey;
  params?: Record<string, number>;
}

export const FILTER_NUMBER_MODES: FilterModeOption[] = [
  { mode: "custom", key: "canvas_filter_mode_custom" },
  { mode: "top10", key: "canvas_filter_mode_top10" },
  { mode: "aboveAverage", key: "canvas_filter_dyn_above_average" },
  { mode: "belowAverage", key: "canvas_filter_dyn_below_average" },
];

export const FILTER_DATE_MODES: FilterModeOption[] = [
  { mode: "custom", key: "canvas_filter_mode_custom" },
  { mode: "today", key: "canvas_filter_dyn_today" },
  { mode: "yesterday", key: "canvas_filter_dyn_yesterday" },
  { mode: "tomorrow", key: "canvas_filter_dyn_tomorrow" },
  { mode: "thisWeek", key: "canvas_filter_dyn_this_week" },
  { mode: "lastWeek", key: "canvas_filter_dyn_last_week" },
  { mode: "thisMonth", key: "canvas_filter_dyn_this_month" },
  { mode: "lastMonth", key: "canvas_filter_dyn_last_month" },
  { mode: "nextMonth", key: "canvas_filter_dyn_next_month" },
  { mode: "thisQuarter", key: "canvas_filter_dyn_this_quarter" },
  { mode: "lastQuarter", key: "canvas_filter_dyn_last_quarter" },
  { mode: "thisYear", key: "canvas_filter_dyn_this_year" },
  { mode: "lastYear", key: "canvas_filter_dyn_last_year" },
  { mode: "yearToDate", key: "canvas_filter_dyn_year_to_date" },
  ...[1, 2, 3, 4].map((n) => ({ mode: `Q${n}`, key: "canvas_filter_dyn_quarter" as const, params: { n } })),
  ...[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12].map((n) => ({ mode: `M${n}`, key: "canvas_filter_dyn_month" as const, params: { n } })),
];

const DAY = 86_400_000;
const EPOCH = Date.UTC(1899, 11, 30);

/** `yyyy-mm-dd` → serial, or null. */
export function dateToSerial(s: string): number | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(s.trim());
  if (!m) return null;
  const t = Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
  return Number.isFinite(t) ? Math.round((t - EPOCH) / DAY) : null;
}

/** Serial → `yyyy-mm-dd`. */
export function serialToDate(n: number): string {
  const d = new Date(EPOCH + Math.floor(n) * DAY);
  const pad = (x: number) => String(x).padStart(2, "0");
  return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}`;
}

/**
 * The form's starting state for `column` (its current rule, if it has one), numbers with the signs of
 * `locale`. The file keeps them with a `.`.
 */
export function filterRuleDraft(kind: FilterRuleKind, column?: FilterColumn | null, locale?: OfficeLocale): FilterRuleDraft {
  const signs = numbersOf(locale);
  const typed = (n: number, val: string) => (val.trim() && Number.isFinite(n) ? plainNumberText(n, signs) : val);
  const d: FilterRuleDraft = { mode: "custom", and: true, conds: [{ op: kind === "number" ? "greaterThan" : "equal", val: "" }, { op: "", val: "" }], top: true, percent: false, n: "10" };
  if (!column) return d;
  if (column.custom?.conds.length) {
    d.and = column.custom.and;
    column.custom.conds.slice(0, 2).forEach((c, i) => {
      const n = Number(c.val);
      d.conds[i] = { op: c.op, val: kind === "date" && c.val.trim() && Number.isFinite(n) ? serialToDate(n) : typed(n, c.val) };
    });
  } else if (column.top10) {
    d.mode = "top10";
    d.top = column.top10.top;
    d.percent = column.top10.percent;
    d.n = String(column.top10.val);
  } else if (column.dynamic) {
    const modes = kind === "number" ? FILTER_NUMBER_MODES : FILTER_DATE_MODES;
    if (modes.some((m) => m.mode === column.dynamic?.type)) d.mode = column.dynamic.type;
  }
  return d;
}

/** The rule the form writes, or null while it is incomplete; its numbers are typed with the signs of `locale`. */
export function filterRuleOf(kind: FilterRuleKind, d: FilterRuleDraft, locale?: OfficeLocale): FilterRule | null {
  const signs = numbersOf(locale);
  if (d.mode === "top10") {
    const n = Number(String(d.n ?? "").trim() || NaN);
    if (!Number.isFinite(n) || n <= 0 || n > 500) return null;
    return { top10: { top: d.top, percent: d.percent, val: n } };
  }
  if (d.mode !== "custom") return { dynamic: { type: d.mode } };
  const conds = [];
  for (const [i, c] of d.conds.entries()) {
    if (!c.op) {
      if (i === 0) return null;
      continue;
    }
    const raw = String(c.val ?? "").trim();
    let val: string;
    if (kind === "date") {
      const s = dateToSerial(raw);
      if (s === null) return null;
      val = String(s);
    } else {
      const n = readTyped(raw, signs);
      if (n === null) return null;
      val = String(n);
    }
    conds.push({ op: c.op, val });
  }
  return { custom: { and: conds.length > 1 && d.and, conds } };
}
