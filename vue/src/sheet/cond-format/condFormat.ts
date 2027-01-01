/** What `CondFormatDialog` needs of its host, the toolbar's list, and a rule in words. */
import type { CondFormatChange, CondKind, CondPointKind, CondRule, CondType } from "amba-office-render";
import type { Ref } from "vue";
import type { FormatOption } from "../../format-bar";
import type { OfficeMessageKey, OfficeMessageParams } from "../../i18n";

/** The form of one rule. */
export interface CondFormStart {
  /** The rule that is changed; null for a new one. */
  rule: CondRule | null;
  /** What a new one starts as. */
  type: CondType;
  range: string;
}

export interface CondFormatPort {
  /** What is open: the rules of the sheet, or the form of one. */
  view: Ref<"rules" | "form" | null>;
  /** The first to count first; null while they are read. */
  rules: Ref<CondRule[] | null>;
  /** They could not be read. */
  failed: Ref<boolean>;
  form: Ref<CondFormStart | null>;
  edit: (rule: CondRule | null, type?: CondType) => void;
  /** Writes a change of the list. */
  change: (c: CondFormatChange) => Promise<boolean>;
  /** Writes what the form made. */
  save: (c: CondFormatChange) => Promise<void>;
  /** Leaves the form. */
  back: () => void;
  close: () => void;
}

type Text = (key: OfficeMessageKey, params?: OfficeMessageParams) => string;

/** The entries of the toolbar's list. */
export const condMenu = (t: Text): FormatOption[] => [
  { value: "form:value", label: t("cf_menu_value") },
  { value: "form:text", label: t("cf_menu_text") },
  { value: "form:date", label: t("cf_menu_date") },
  { value: "form:duplicates", label: t("cf_menu_duplicates") },
  { value: "form:rank", label: t("cf_menu_rank") },
  { value: "form:average", label: t("cf_menu_average") },
  { value: "add:scale", label: t("cf_type_scale"), groupStart: true },
  { value: "add:bar", label: t("cf_type_bar") },
  { value: "add:icons", label: t("cf_type_icons") },
  { value: "form:formula", label: t("cf_menu_formula"), groupStart: true },
  { value: "manage", label: t("cf_manage") },
  { value: "clear:selection", label: t("cf_clear_selection"), groupStart: true },
  { value: "clear:sheet", label: t("cf_clear_sheet") },
];

export const typeKey = (type: CondType): OfficeMessageKey => `cf_type_${type}`;
export const pointKey = (kind: CondPointKind): OfficeMessageKey => `cf_point_${kind}`;

/** A rule in a few words. */
export function condWords(kind: CondKind, t: Text): string {
  switch (kind.type) {
    case "cellIs": {
      const [a = "", b = ""] = kind.formulas;
      return b ? t(kind.operator === "between" ? "cf_says_between" : "cf_says_notBetween", { a, b }) : `${t(`cf_op_${kind.operator}`)} ${a}`;
    }
    case "expression":
      return kind.formula;
    case "text":
      return `${t(`cf_text_${kind.operator}`)} “${kind.text}”`;
    case "timePeriod":
      return `${t("cf_type_date")}: ${t(`cf_period_${kind.period}`)}`;
    case "blanks":
      return t(kind.blank ? "cf_blank" : "cf_not_blank");
    case "errors":
      return t(kind.error ? "cf_error" : "cf_not_error");
    case "duplicates":
      return t(kind.unique ? "cf_unique" : "cf_duplicate");
    case "top10":
      return `${t(kind.bottom ? "cf_bottom" : "cf_top")} ${kind.rank}${kind.percent ? "%" : ""}`;
    case "aboveAverage": {
      const side = kind.above ? "above" : "below";
      return kind.std_dev ? t(`cf_average_${side}N`, { n: kind.std_dev }) : t(`cf_average_${side}${kind.equal ? "Equal" : ""}`);
    }
    case "colorScale":
      return t("cf_type_scale");
    case "dataBar":
      return t("cf_type_bar");
    case "iconSet":
      return t("cf_type_icons");
    default:
      return t("cf_other");
  }
}
