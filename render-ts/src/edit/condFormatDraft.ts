/** The form of a conditional format: what a person has chosen and typed so far, and the rule it makes. */
import { ICON_SETS } from "../grid/cellDecor.js";
import { condColor, condHex, type CondKind, type CondOperator, type CondPeriod, type CondPoint, type CondScale, type CondStyle, type CondTextOperator } from "./condFormat.js";

/** The kinds of rule a form offers, in its order. */
export const COND_TYPES = ["value", "text", "date", "duplicates", "rank", "average", "blanks", "errors", "formula", "scale", "bar", "icons"] as const;
export type CondType = (typeof COND_TYPES)[number];

export interface CondDraft {
  type: CondType;
  operator: CondOperator;
  a: string;
  b: string;
  textOperator: CondTextOperator;
  text: string;
  period: CondPeriod;
  /** `duplicates`: the values that occur once. `blanks`, `errors`: the cells that are none. */
  not: boolean;
  bottom: boolean;
  rank: string;
  percent: boolean;
  /** Above, above or equal, below, below or equal; then one to three deviations above or below. */
  average: CondAverage;
  formula: string;
  /** For each of the three that paint. */
  points: Record<"scale" | "bar" | "icons", CondPoint[]>;
  scaleColors: string[];
  barColor: string;
  iconSet: string;
  reverse: boolean;
  showValue: boolean;
  /** Shortest and longest bar. */
  length: [number, number];
}

export const COND_AVERAGES = ["above", "below", "aboveEqual", "belowEqual", "above1", "below1", "above2", "below2", "above3", "below3"] as const;
export type CondAverage = (typeof COND_AVERAGES)[number];

/** The looks a form offers, as `[fill, text]`. */
export const COND_LOOKS: CondStyle[] = (
  [
    ["FFC7CE", "9C0006"],
    ["FFEB9C", "9C5700"],
    ["C6EFCE", "006100"],
    ["FFC7CE", null],
    [null, "9C0006"],
  ] as [string | null, string | null][]
).map(([fill, fontColor]) => ({ fill, fontColor, bold: false, italic: false, underline: false, strike: false }));

const point = (kind: CondPoint["kind"], val = "", gte = true): CondPoint => ({ kind, val, gte });
/** The thresholds of `n` icons: even shares. */
export const iconPoints = (n: number): CondPoint[] => Array.from({ length: n }, (_, i) => point("percent", String(Math.round((i * 100) / n))));
export const iconCount = (set: string) => ICON_SETS.find(([name]) => name === set)?.[1] ?? 3;

export function newCondDraft(type: CondType = "value"): CondDraft {
  return {
    type,
    operator: "greaterThan",
    a: "",
    b: "",
    textOperator: "containsText",
    text: "",
    period: "today",
    not: false,
    bottom: false,
    rank: "10",
    percent: false,
    average: "above",
    formula: "",
    points: { scale: [point("min"), point("percentile", "50"), point("max")], bar: [point("min"), point("max")], icons: iconPoints(3) },
    scaleColors: ["F8696B", "FFEB84", "63BE7B"],
    barColor: "638EC6",
    iconSet: "3TrafficLights1",
    reverse: false,
    showValue: true,
    length: [10, 90],
  };
}

/** The form for a rule that is there; `null` for one that no form can show. */
export function condDraftOf(kind: CondKind): CondDraft | null {
  const d = newCondDraft();
  const scaleOf = (type: "scale" | "bar" | "icons", s: CondScale) => {
    d.type = type;
    d.points[type] = s.cfvos.map((v) => ({ ...v }));
    d.showValue = s.showValue;
  };
  switch (kind.type) {
    case "cellIs":
      return { ...d, operator: kind.operator, a: kind.formulas[0] ?? "", b: kind.formulas[1] ?? "" };
    case "expression":
      return { ...d, type: "formula", formula: kind.formula };
    case "text":
      return { ...d, type: "text", textOperator: kind.operator, text: kind.text };
    case "timePeriod":
      return { ...d, type: "date", period: kind.period };
    case "blanks":
      return { ...d, type: "blanks", not: !kind.blank };
    case "errors":
      return { ...d, type: "errors", not: !kind.error };
    case "duplicates":
      return { ...d, type: "duplicates", not: kind.unique };
    case "top10":
      return { ...d, type: "rank", rank: String(kind.rank), percent: kind.percent, bottom: kind.bottom };
    case "aboveAverage": {
      const average = `${kind.above ? "above" : "below"}${kind.std_dev || (kind.equal ? "Equal" : "")}` as CondAverage;
      return COND_AVERAGES.includes(average) ? { ...d, type: "average", average } : null;
    }
    case "colorScale":
      scaleOf("scale", kind.scale);
      d.scaleColors = kind.scale.colors.map(condHex);
      return d;
    case "dataBar":
      scaleOf("bar", kind.scale);
      d.barColor = condHex(kind.scale.colors[0]);
      d.length = [...kind.scale.length];
      return d;
    case "iconSet":
      scaleOf("icons", kind.scale);
      d.iconSet = kind.scale.iconSet;
      d.reverse = kind.scale.reverse;
      return d;
    default:
      return null;
  }
}

/** The rule a form makes; `null` while something is missing. */
export function condKindOf(d: CondDraft): CondKind | null {
  switch (d.type) {
    case "value": {
      const values = d.operator === "between" || d.operator === "notBetween" ? [d.a, d.b] : [d.a];
      return values.every((v) => v.trim()) ? { type: "cellIs", operator: d.operator, formulas: values } : null;
    }
    case "text":
      return d.text ? { type: "text", operator: d.textOperator, text: d.text } : null;
    case "date":
      return { type: "timePeriod", period: d.period };
    case "duplicates":
      return { type: "duplicates", unique: d.not };
    case "blanks":
      return { type: "blanks", blank: !d.not };
    case "errors":
      return { type: "errors", error: !d.not };
    case "rank": {
      const rank = Number(d.rank);
      return Number.isInteger(rank) && rank >= 1 && rank <= (d.percent ? 100 : 1000) ? { type: "top10", rank, percent: d.percent, bottom: d.bottom } : null;
    }
    case "average":
      return { type: "aboveAverage", above: d.average.startsWith("above"), equal: d.average.endsWith("Equal"), std_dev: Number(/\d$/.exec(d.average)?.[0] ?? 0) };
    case "formula":
      return d.formula.replace(/^\s*=/, "").trim() ? { type: "expression", formula: d.formula } : null;
    default:
      return scaleKind(d, d.type);
  }
}

function scaleKind(d: CondDraft, type: "scale" | "bar" | "icons"): CondKind | null {
  const cfvos = d.points[type].map((p) => (p.kind === "min" || p.kind === "max" ? { ...p, val: "" } : { ...p }));
  if (cfvos.some((p) => p.kind !== "min" && p.kind !== "max" && !p.val.trim())) return null;
  const colors = type === "scale" ? d.scaleColors.slice(0, cfvos.length) : type === "bar" ? [d.barColor] : [];
  const scale: CondScale = {
    cfvos,
    colors: colors.map(condColor),
    iconSet: type === "icons" ? d.iconSet : "",
    reverse: type === "icons" && d.reverse,
    showValue: type === "scale" || d.showValue,
    length: type === "bar" ? d.length : [10, 90],
  };
  return { type: type === "scale" ? "colorScale" : type === "bar" ? "dataBar" : "iconSet", scale };
}

/** Gives a colour scale two or three colours. */
export function setScaleSize(d: CondDraft, size: 2 | 3): void {
  const p = d.points.scale;
  if (p.length === size) return;
  if (size === 2) {
    p.splice(1, 1);
    d.scaleColors.splice(1, 1);
  } else {
    p.splice(1, 0, point("percentile", "50"));
    d.scaleColors.splice(1, 0, "FFEB84");
  }
}

/** Takes another icon set; one with another number of icons gets even shares. */
export function setIconSet(d: CondDraft, set: string): void {
  const n = iconCount(set);
  d.iconSet = set;
  if (d.points.icons.length !== n) d.points.icons = iconPoints(n);
}
