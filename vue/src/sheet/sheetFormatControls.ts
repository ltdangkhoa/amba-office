/**
 * The controls of a sheet's format bar (`OfficeFormatBar`) for the active cell's format. The pure
 * rules (a picked control as one format action, the format shown at once, the number, date, border
 * and alignment presets, the format keys) live in amba-office-render; this module builds the bar's
 * `FormatControl`s from them.
 *
 * The ids and their order are stable: the bar's `data-testid`s are made of them, and a host may put
 * its own controls at a place it finds by id.
 */
import {
  BORDER_PRESETS,
  CELL_FORMAT_DEFAULTS,
  cellStyleLabelKey,
  CUSTOM_NUMBER,
  DATE_CODES,
  hAlignIcon,
  H_ALIGNS,
  NUMBER_CODE_PREFIX,
  NUMBER_CODES,
  NUMBER_PRESETS,
  numberEntry,
  sameNumberCode,
  V_ALIGNS,
  vAlignIcon,
  type SpreadsheetCellFormat,
} from "amba-office-render";
import { FONTS, SIZES, type FormatControl, type FormatOption } from "../format-bar";
import type { SheetTextKey, SheetTextParams } from "./sheetEditPorts";

/**
 * The bar's controls for the format `f` (null: not read yet, the defaults are shown). `t` gives the
 * texts, `mod` is the key name of the shortcuts (`modKey()`), `lang` the language of the date samples.
 */
export function sheetFormatControls(f: SpreadsheetCellFormat | null, t: (key: SheetTextKey, params?: SheetTextParams) => string, mod: string, lang = "en"): FormatControl[] {
  const font = f?.fontName ?? CELL_FORMAT_DEFAULTS.fontName;
  const size = f?.fontSize ?? CELL_FORMAT_DEFAULTS.fontSize;
  const h = f?.hAlign ?? CELL_FORMAT_DEFAULTS.hAlign;
  const v = f?.vAlign ?? CELL_FORMAT_DEFAULTS.vAlign;
  const entry = numberEntry(f);
  const codeOption = (i: number): FormatOption => ({ value: NUMBER_CODE_PREFIX + NUMBER_CODES[i][0], label: t(NUMBER_CODES[i][1]), active: entry === NUMBER_CODE_PREFIX + NUMBER_CODES[i][0] });
  const numberOptions: FormatOption[] = [
    { value: "general", label: t("fmt_num_general"), active: entry === "general" },
    codeOption(0),
    { value: "number", label: t("fmt_num_number"), active: entry === "number" },
    codeOption(1),
    ...NUMBER_PRESETS.slice(2).map(([p, key]) => ({ value: p, label: t(key), active: entry === p })),
    { value: CUSTOM_NUMBER, label: t("fmt_num_more"), icon: "mdi:dots-horizontal", active: entry === null, groupStart: true },
  ];
  const code = f?.numFormat ?? "";
  const dateOptions: FormatOption[] = [
    ...DATE_CODES.map((d) => ({ value: NUMBER_CODE_PREFIX + d.code, label: lang === "vi" ? d.vi : d.en, active: sameNumberCode(d.code, code) })),
    { value: CUSTOM_NUMBER, label: t("fmt_date_custom"), icon: "mdi:pencil-outline", groupStart: true },
  ];
  const numberText = numberOptions.find((o) => o.active && o.value !== CUSTOM_NUMBER)?.label ?? t("fmt_num_custom");
  const styles: FormatOption[] = (f?.styles ?? []).map((s, i) => {
    const key = cellStyleLabelKey(s);
    return {
      value: s.name,
      label: key ? t(key) : s.name,
      active: (f?.cellStyle ?? "Normal").toLowerCase() === s.name.toLowerCase(),
      preview: { bold: s.bold, color: s.fontColor, fill: s.fill, underlined: s.underlined },
      groupStart: i > 0 && !s.builtin && !!f?.styles[i - 1]?.builtin,
    };
  });
  return [
    { kind: "menu", id: "number", icon: "mdi:numeric", label: t("fmt_number"), text: numberText, options: numberOptions },
    { kind: "menu", id: "date", icon: "mdi:calendar-month-outline", label: t("fmt_date_menu"), options: dateOptions },
    { kind: "button", id: "thousands", icon: "mdi:comma", label: t("fmt_thousands"), secondary: true },
    { kind: "button", id: "decimalsUp", icon: "mdi:decimal-increase", label: t("fmt_dec_up"), secondary: true },
    { kind: "button", id: "decimalsDown", icon: "mdi:decimal-decrease", label: t("fmt_dec_down"), secondary: true },
    { kind: "separator", id: "sep-number" },
    { kind: "select", id: "font", label: t("fmt_font"), value: font, options: FONTS.map((x) => ({ value: x, label: x })), width: 124 },
    { kind: "select", id: "size", label: t("fmt_size"), value: String(size), options: SIZES.map((x) => ({ value: String(x), label: String(x) })), width: 48, numeric: true },
    { kind: "separator", id: "sep-font" },
    { kind: "toggle", id: "bold", icon: "mdi:format-bold", label: t("fmt_bold"), shortcut: `${mod}B`, active: !!f?.bold },
    { kind: "toggle", id: "italic", icon: "mdi:format-italic", label: t("fmt_italic"), shortcut: `${mod}I`, active: !!f?.italic },
    { kind: "toggle", id: "underline", icon: "mdi:format-underline", label: t("fmt_underline"), shortcut: `${mod}U`, active: !!f?.underline },
    { kind: "toggle", id: "strike", icon: "mdi:format-strikethrough-variant", label: t("fmt_strike"), active: !!f?.strike, secondary: true },
    { kind: "color", id: "fontColor", icon: "mdi:format-color-text", label: t("fmt_font_color"), value: f?.fontColor ?? null, noneLabel: t("fmt_color_auto"), recentLabel: t("fmt_color_recent") },
    { kind: "color", id: "fill", icon: "mdi:format-color-fill", label: t("fmt_fill"), value: f?.fill ?? null, noneLabel: t("fmt_color_none"), recentLabel: t("fmt_color_recent") },
    { kind: "separator", id: "sep-align" },
    { kind: "menu", id: "borders", icon: "mdi:border-all-variant", label: t("fmt_borders"), options: BORDER_PRESETS.map(([p, icon, key], i) => ({ value: p, icon, label: t(key), groupStart: i === 4 })) },
    { kind: "toggle", id: "merge", icon: f?.merged ? "mdi:table-split-cell" : "mdi:table-merge-cells", label: t(f?.merged ? "fmt_unmerge" : "fmt_merge"), active: !!f?.merged },
    { kind: "separator", id: "sep-merge" },
    { kind: "menu", id: "align", icon: hAlignIcon(h), label: t("fmt_align"), options: H_ALIGNS.map(([a, icon, key]) => ({ value: a, icon, label: t(key), active: h === a })) },
    { kind: "menu", id: "valign", icon: vAlignIcon(v), label: t("fmt_valign"), options: V_ALIGNS.map(([a, icon, key]) => ({ value: a, icon, label: t(key), active: v === a })), secondary: true },
    { kind: "toggle", id: "wrap", icon: "mdi:wrap", label: t("fmt_wrap"), active: !!f?.wrap, secondary: true },
    { kind: "separator", id: "sep-styles", secondary: true },
    { kind: "menu", id: "cellStyle", icon: "mdi:palette-swatch-outline", label: t("fmt_cell_styles"), options: styles, disabled: !styles.length, secondary: true },
    { kind: "button", id: "painter", icon: "mdi:format-paint", label: t("fmt_painter"), secondary: true },
    { kind: "button", id: "clear", icon: "mdi:format-clear", label: t("fmt_clear"), secondary: true },
  ];
}
