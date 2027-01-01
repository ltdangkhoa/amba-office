/**
 * The number, date and text rule form of a filter column, as pure state: a draft read from the
 * column's current rule, and the rule it writes back (`customFilters`, `top10` or
 * `dynamicFilter`). A text condition such as "contains" is written as the file keeps it, a
 * comparison with a pattern (`*tea*`); a `*` or `?` in the typed text stands for any letters or
 * one letter, and `~` before it for the sign itself, as in Excel. Dates are typed as `yyyy-mm-dd` and written as serial numbers (1900 date
 * system), as Excel stores them. Labels are keys for the host to translate.
 */
import { numbersOf, plainNumberText, readTyped, type OfficeLocale } from "./numberLocale.js";
import type { CustomCond, CustomOp, FilterColumn, FilterRule } from "./editTransport.js";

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
  | "canvas_filter_op_begins"
  | "canvas_filter_op_not_begins"
  | "canvas_filter_op_ends"
  | "canvas_filter_op_not_ends"
  | "canvas_filter_op_contains"
  | "canvas_filter_op_not_contains"
  | "canvas_filter_mode_custom"
  | "canvas_filter_mode_between"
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

export type FilterRuleKind = "number" | "date" | "text";

/** A comparison with a part of a text. */
export type FilterTextOp = "beginsWith" | "notBeginsWith" | "endsWith" | "notEndsWith" | "contains" | "notContains";

/** One condition of the form: no operator (`""`) leaves the second one out. */
export interface FilterCondDraft {
  op: CustomOp | FilterTextOp | "";
  val: string;
}

export interface FilterRuleDraft {
  /** `custom`, `between` (the values of the two conditions are its ends), `top10`, or a dynamic filter type (`aboveAverage`, `thisMonth`, `Q1`, …). */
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

export const FILTER_TEXT_OPS: { op: CustomOp | FilterTextOp; key: FilterRuleLabelKey }[] = [
  { op: "contains", key: "canvas_filter_op_contains" },
  { op: "notContains", key: "canvas_filter_op_not_contains" },
  { op: "equal", key: "canvas_filter_op_eq" },
  { op: "notEqual", key: "canvas_filter_op_ne" },
  { op: "beginsWith", key: "canvas_filter_op_begins" },
  { op: "notBeginsWith", key: "canvas_filter_op_not_begins" },
  { op: "endsWith", key: "canvas_filter_op_ends" },
  { op: "notEndsWith", key: "canvas_filter_op_not_ends" },
  { op: "greaterThan", key: "canvas_filter_op_gt" },
  { op: "greaterThanOrEqual", key: "canvas_filter_op_gte" },
  { op: "lessThan", key: "canvas_filter_op_lt" },
  { op: "lessThanOrEqual", key: "canvas_filter_op_lte" },
];

/** How each text comparison is kept: the comparison, and whether any text may come before and after. */
const TEXT_PATTERNS: Record<FilterTextOp, { op: "equal" | "notEqual"; before: boolean; after: boolean }> = {
  beginsWith: { op: "equal", before: false, after: true },
  notBeginsWith: { op: "notEqual", before: false, after: true },
  endsWith: { op: "equal", before: true, after: false },
  notEndsWith: { op: "notEqual", before: true, after: false },
  contains: { op: "equal", before: true, after: true },
  notContains: { op: "notEqual", before: true, after: true },
};

const isTextOp = (op: string): op is FilterTextOp => Object.hasOwn(TEXT_PATTERNS, op);

/** A kept comparison as the form shows it: `*tea*` is "contains tea". */
function textCond(op: CustomOp, val: string): FilterCondDraft {
  if (op !== "equal" && op !== "notEqual") return { op, val };
  // A `*` at the end after an odd number of `~` is the sign itself.
  const after = val.endsWith("*") && /~*$/.exec(val.slice(0, -1))![0].length % 2 === 0;
  const before = val.startsWith("*");
  const text = val.slice(before ? 1 : 0, after ? -1 : undefined);
  const named = (Object.keys(TEXT_PATTERNS) as FilterTextOp[]).find((k) => {
    const p = TEXT_PATTERNS[k];
    return p.op === op && p.before === before && p.after === after;
  });
  return named && val.length > 1 && text ? { op: named, val: text } : { op, val };
}

export interface FilterModeOption {
  mode: string;
  key: FilterRuleLabelKey;
  params?: Record<string, number>;
}

export const FILTER_NUMBER_MODES: FilterModeOption[] = [
  { mode: "custom", key: "canvas_filter_mode_custom" },
  { mode: "between", key: "canvas_filter_mode_between" },
  { mode: "top10", key: "canvas_filter_mode_top10" },
  { mode: "aboveAverage", key: "canvas_filter_dyn_above_average" },
  { mode: "belowAverage", key: "canvas_filter_dyn_below_average" },
];

export const FILTER_DATE_MODES: FilterModeOption[] = [
  { mode: "custom", key: "canvas_filter_mode_custom" },
  { mode: "between", key: "canvas_filter_mode_between" },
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
  const d: FilterRuleDraft = { mode: "custom", and: true, conds: [{ op: ({ number: "greaterThan", date: "equal", text: "contains" } as const)[kind], val: "" }, { op: "", val: "" }], top: true, percent: false, n: "10" };
  if (!column) return d;
  if (column.custom?.conds.length) {
    d.and = column.custom.and;
    column.custom.conds.slice(0, 2).forEach((c, i) => {
      if (kind === "text") {
        d.conds[i] = textCond(c.op, c.val);
        return;
      }
      const n = Number(c.val);
      d.conds[i] = { op: c.op, val: kind === "date" && c.val.trim() && Number.isFinite(n) ? serialToDate(n) : typed(n, c.val) };
    });
    const [a, b] = d.conds;
    if (kind !== "text" && d.and && a.op === "lessThanOrEqual" && b.op === "greaterThanOrEqual") d.conds = [b, a];
    if (kind !== "text" && d.and && d.conds[0].op === "greaterThanOrEqual" && d.conds[1].op === "lessThanOrEqual") d.mode = "between";
  } else if (kind === "text") {
    return d;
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
  const between = d.mode === "between";
  if (d.mode !== "custom" && !between) return { dynamic: { type: d.mode } };
  const conds: CustomCond[] = [];
  const asked: FilterCondDraft[] = between ? [{ op: "greaterThanOrEqual", val: d.conds[0].val }, { op: "lessThanOrEqual", val: d.conds[1].val }] : d.conds;
  for (const [i, c] of asked.entries()) {
    if (!c.op) {
      if (i === 0) return null;
      continue;
    }
    if (kind === "text" || isTextOp(c.op)) {
      const text = String(c.val ?? "");
      if (!text) return null;
      const p = isTextOp(c.op) ? TEXT_PATTERNS[c.op] : null;
      conds.push(p ? { op: p.op, val: `${p.before ? "*" : ""}${text}${p.after ? "*" : ""}` } : { op: c.op as CustomOp, val: text });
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
  // The ends typed the other way round mean the same.
  if (between && Number(conds[0].val) > Number(conds[1].val)) [conds[0].val, conds[1].val] = [conds[1].val, conds[0].val];
  return { custom: { and: between || (conds.length > 1 && d.and), conds } };
}
