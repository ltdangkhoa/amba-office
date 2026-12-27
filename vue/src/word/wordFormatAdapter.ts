/**
 * The Word adapter of the shared office format bar: the format
 * readout at the caret or over the selection (read by Rust, `docx_run_format`) → the bar's
 * controls; a picked control → one `docx_format` action; the readout patched at once for an
 * action (the bar answers before the pages are laid out again). Pure functions;
 * `useWordFormat` wires them to the page view. Same control ids as Excel's where they mean the
 * same (font, size, bold, italic, underline, strike, fontColor, fill = highlight, align).
 */
import type { WordTextKey } from "./wordMessages";
import { cutText } from "amba-office-render";
import { caretWord, FONTS, SIZES, type FormatControl, type FormatOption } from "../format-bar";
import type { DocxFormatChange, DocxNumberKind, DocxRunFormat, DocxBorderPreset, DocxTableEdit } from "./types";
import type { TableMenuState, TableTarget } from "./tableTarget";

/** Largest table the "Table" picker's number fields take (the host takes up to 500 x 63 pasted). */
export const MAX_NEW_ROWS = 100;
export const MAX_NEW_COLS = 20;

type T = (key: WordTextKey, params?: Record<string, string | number>) => string;

const ALIGN: Array<["left" | "center" | "right" | "justify", string, WordTextKey]> = [
  ["left", "mdi:format-align-left", "fmt_align_left"],
  ["center", "mdi:format-align-center", "fmt_align_center"],
  ["right", "mdi:format-align-right", "fmt_align_right"],
  ["justify", "mdi:format-align-justify", "wfmt_align_justify"],
];

export const LINES = [1, 1.15, 1.5, 2, 2.5, 3];
/** Word's "Add space before/after paragraph", points. */
export const ADD_SPACE_PT = 12;

/** The numbering picker: kind and its sample, shown as is in every language. */
export const NUMBER_KINDS: Array<[DocxNumberKind, string]> = [
  ["decimal", "1. 2. 3."],
  ["legal", "1. / 1.1. / 1.1.1."],
  ["letterParen", "a) b) c)"],
  ["romanParen", "i) ii) iii)"],
  ["upperRoman", "I. II. III."],
];
/** The spacing menu entry that opens the paragraph dialog (indents). */
export const INDENT_DIALOG = "indent:dialog";

/** Display names of Word's built-in paragraph styles (the file keeps its own name). */
const BUILTIN: Record<string, WordTextKey> = {
  normal: "fmt_style_normal",
  title: "fmt_style_title",
  heading1: "fmt_style_heading1",
  heading2: "fmt_style_heading2",
  heading3: "wfmt_style_heading3",
  caption: "wfmt_style_caption",
};

/** The controls ids that change runs (they need text to apply to). */
export const RUN_IDS = new Set(["font", "size", "bold", "italic", "underline", "strike", "fontColor", "fill"]);

function styleLabel(t: T, s: { name: string; builtin: string | null }): string {
  return s.builtin && BUILTIN[s.builtin] ? t(BUILTIN[s.builtin]) : s.name;
}

/** The bar's controls for the readout `f` (null: not read yet; font and size are empty then). */
export function wordControls(f: DocxRunFormat | null, t: T, mod: string): FormatControl[] {
  const align = f?.align ?? "left";
  const alignIcon = ALIGN.find(([a]) => a === align)?.[1] ?? "mdi:format-align-left";
  const styles: FormatOption[] = (f?.styles ?? []).map((s, i, all) => ({
    value: s.id,
    label: styleLabel(t, s),
    active: f?.style === s.id,
    preview: { bold: s.builtin?.startsWith("heading") || s.builtin === "title" },
    groupStart: i > 0 && !s.builtin && !!all[i - 1]?.builtin,
  }));
  const current = f?.styles?.find((s) => s.id === f.style);
  const spacing: FormatOption[] = [
    ...LINES.map((n) => ({ value: `line:${n}`, label: n.toFixed(n === 1.15 ? 2 : 1), active: f?.line !== null && f?.line !== undefined && Math.abs(f.line - n) < 0.01 })),
    f?.spaceBefore ? { value: "before:0", label: t("wfmt_space_before_remove"), groupStart: true } : { value: `before:${ADD_SPACE_PT}`, label: t("wfmt_space_before_add"), groupStart: true },
    f?.spaceAfter ? { value: "after:0", label: t("wfmt_space_after_remove") } : { value: `after:${ADD_SPACE_PT}`, label: t("wfmt_space_after_add") },
    { value: INDENT_DIALOG, label: t("wpara_open"), icon: "mdi:format-indent-increase", groupStart: true },
  ];
  return [
    {
      kind: "menu",
      id: "style",
      icon: "mdi:format-pilcrow",
      label: t("wfmt_styles"),
      text: current ? styleLabel(t, current) : t("fmt_style_normal"),
      options: styles,
      disabled: !styles.length,
    },
    { kind: "separator", id: "sep-style" },
    { kind: "select", id: "font", label: t("fmt_font"), value: f?.font ?? "", options: FONTS.map((x) => ({ value: x, label: x })), width: 124 },
    { kind: "select", id: "size", label: t("fmt_size"), value: String(f?.size ?? ""), options: SIZES.map((x) => ({ value: String(x), label: String(x) })), width: 48, numeric: true },
    { kind: "separator", id: "sep-font" },
    { kind: "toggle", id: "bold", icon: "mdi:format-bold", label: t("fmt_bold"), shortcut: `${mod}B`, active: !!f?.bold },
    { kind: "toggle", id: "italic", icon: "mdi:format-italic", label: t("fmt_italic"), shortcut: `${mod}I`, active: !!f?.italic },
    { kind: "toggle", id: "underline", icon: "mdi:format-underline", label: t("fmt_underline"), shortcut: `${mod}U`, active: !!f?.underline },
    { kind: "toggle", id: "strike", icon: "mdi:format-strikethrough-variant", label: t("fmt_strike"), active: !!f?.strike, secondary: true },
    { kind: "color", id: "fontColor", icon: "mdi:format-color-text", label: t("fmt_font_color"), value: f?.color && f.color !== "auto" ? f.color : null, noneLabel: t("fmt_color_auto"), recentLabel: t("fmt_color_recent") },
    { kind: "color", id: "fill", icon: "mdi:format-color-highlight", label: t("wfmt_highlight"), value: f?.highlight && f.highlight !== "none" ? f.highlight : null, noneLabel: t("wfmt_highlight_none"), recentLabel: t("fmt_color_recent") },
    { kind: "separator", id: "sep-para" },
    { kind: "menu", id: "align", icon: alignIcon, label: t("fmt_align"), options: ALIGN.map(([a, icon, key]) => ({ value: a, icon, label: t(key), active: f?.align === a })) },
    { kind: "menu", id: "spacing", icon: "mdi:format-line-spacing", label: t("wfmt_spacing"), options: spacing },
    { kind: "toggle", id: "bullets", icon: "mdi:format-list-bulleted", label: t("wfmt_bullets"), active: f?.list === "bullet", disabled: !!f && !f.canBullet && f.list !== "bullet" },
    { kind: "toggle", id: "numbering", icon: "mdi:format-list-numbered", label: t("wfmt_numbering"), active: f?.list === "number", disabled: !!f && !f.canNumber && f.list !== "number" },
    {
      kind: "menu",
      id: "numberKind",
      icon: "mdi:order-numeric-ascending",
      label: t("wfmt_number_kinds"),
      options: NUMBER_KINDS.map(([value, label]) => ({ value, label, active: f?.list === "number" && f.numberKind === value })),
      disabled: !!f && !f.canNumber,
    },
    { kind: "button", id: "indentLess", icon: "mdi:format-indent-decrease", label: t("wfmt_indent_less"), disabled: !f?.indentLeft, secondary: true },
    { kind: "button", id: "indentMore", icon: "mdi:format-indent-increase", label: t("wfmt_indent_more"), secondary: true },
  ];
}

/** The action of control `id` (with the picked `value`) for the readout `f`; null when nothing to do. */
export function wordAction(id: string, value: string | undefined, f: DocxRunFormat | null): DocxFormatChange | null {
  switch (id) {
    case "font":
      return value?.trim() ? { font: cutText(value.trim(), 64) } : null;
    case "size": {
      const n = Number(String(value ?? "").replace(",", "."));
      return Number.isFinite(n) && n >= 1 && n <= 1638 ? { size: Math.round(n * 2) / 2 } : null;
    }
    case "bold":
    case "italic":
    case "underline":
    case "strike":
      // Mixed reads as off: the first press sets it on everything, as Word does.
      return { [id]: !f?.[id] };
    case "fontColor":
      return value === undefined ? null : { color: value || "auto" };
    case "fill":
      return value === undefined ? null : { highlight: value || "none" };
    case "align":
      return value && ALIGN.some(([a]) => a === value) ? { align: value as DocxFormatChange["align"] } : null;
    case "spacing": {
      const [k, v] = (value ?? "").split(":");
      const n = Number(v);
      if (!Number.isFinite(n)) return null;
      if (k === "line") return { line: n };
      if (k === "before") return { spaceBefore: n };
      if (k === "after") return { spaceAfter: n };
      return null;
    }
    case "bullets":
      return { list: "bullet" };
    case "numbering":
      return { list: "number" };
    case "numberKind":
      return NUMBER_KINDS.some(([k]) => k === value) ? { list: "number", numberKind: value as DocxNumberKind } : null;
    case "indentMore":
      return { indent: 1 };
    case "indentLess":
      return { indent: -1 };
    case "style":
      return value ? { style: value } : null;
    default:
      return null;
  }
}

/** The readout after `a`, shown at once while Rust writes (the next read replaces it). */
export function patched(f: DocxRunFormat | null, a: DocxFormatChange): DocxRunFormat | null {
  if (!f) return f;
  const out: DocxRunFormat = { ...f };
  if (a.font) out.font = a.font;
  if (a.size) out.size = a.size;
  for (const k of ["bold", "italic", "underline", "strike"] as const) if (a[k] !== undefined) out[k] = a[k]!;
  if (a.color) out.color = a.color;
  if (a.highlight) out.highlight = a.highlight;
  if (a.align) out.align = a.align;
  if (a.line) out.line = a.line;
  if (a.spaceBefore !== undefined) out.spaceBefore = a.spaceBefore;
  if (a.spaceAfter !== undefined) out.spaceAfter = a.spaceAfter;
  if (a.style) out.style = a.style;
  if (a.numberKind) Object.assign(out, { list: "number", numberKind: a.numberKind });
  else if (a.list === "bullet" || a.list === "number") out.list = f.list === a.list ? "none" : a.list;
  if (a.leftIndent !== undefined) out.indentLeft = a.leftIndent / 20;
  if (a.rightIndent !== undefined) out.indentRight = a.rightIndent / 20;
  if (a.firstLine !== undefined) out.indentFirst = a.firstLine / 20;
  return out;
}

/** The word around code point `at` of `text` when the caret is strictly inside it, as Word
 * formats the word at a caret; null at its edges (the format then waits for the next typed
 * text, amba-office-vue's `pendingFormat`). */
export function wordAround(text: string, at: number): [number, number] | null {
  return caretWord(text, at);
}

// ─── Tables and the page break ───

/** Table menu entries: value, icon, label key; the borders are `border:<preset>`. */
export const TABLE_ITEMS: Array<[string, string, WordTextKey]> = [
  ["rowAbove", "mdi:table-row-plus-before", "wtbl_row_above"],
  ["rowBelow", "mdi:table-row-plus-after", "wtbl_row_below"],
  ["colLeft", "mdi:table-column-plus-before", "wtbl_col_left"],
  ["colRight", "mdi:table-column-plus-after", "wtbl_col_right"],
  ["rowDelete", "mdi:table-row-remove", "wtbl_row_delete"],
  ["colDelete", "mdi:table-column-remove", "wtbl_col_delete"],
  ["merge", "mdi:table-merge-cells", "wtbl_merge"],
  ["split", "mdi:table-split-cell", "wtbl_split"],
  ["border:all", "mdi:border-all-variant", "wtbl_border_all"],
  ["border:outer", "mdi:border-outside", "wtbl_border_outer"],
  ["border:none", "mdi:border-none-variant", "wtbl_border_none"],
  ["border:bottom", "mdi:border-bottom-variant", "wtbl_border_bottom"],
  ["colWidth", "mdi:table-column-width", "wtbl_col_width"],
  ["rowHeight", "mdi:table-row-height", "wtbl_row_height"],
  ["headerRow", "mdi:table-headers-eye", "wtbl_header_row"],
  ["tableDelete", "mdi:table-remove", "wtbl_table_delete"],
];
/** Where a menu group starts. */
const GROUP_START = new Set(["rowDelete", "merge", "border:all", "colWidth"]);

/** Entries that ask for a number first (the size dialog) instead of writing at once. */
export const SIZE_ITEMS = new Set(["colWidth", "rowHeight"]);

/** The label of menu entry `value`: the header toggle says which way it goes. */
export function tableItemLabel(value: string, key: WordTextKey, st: TableMenuState, t: T): string {
  return value === "headerRow" && st.headerOn ? t("wtbl_header_row_off") : t(key);
}

/** Whether menu entry `value` applies in the state `st`. */
export function tableItemEnabled(value: string, st: TableMenuState): boolean {
  if (!st.inTable) return false;
  if (value === "rowDelete") return st.canDeleteRow;
  if (value === "colDelete") return st.canDeleteColumn;
  if (value === "merge") return st.canMerge;
  if (value === "split") return st.canSplit;
  if (value === "headerRow") return st.canHeader;
  return true;
}

function modShortcut(): string {
  return typeof navigator !== "undefined" && /mac/i.test(navigator.platform) ? "⌘" : "Ctrl+";
}

/** The format bar's table controls (the table menu, the cell shading) and the page break button. */
export function tableControls(st: TableMenuState, t: T, canBreak: boolean, canInsert = true): FormatControl[] {
  return [
    { kind: "separator", id: "sep-table" },
    {
      kind: "grid",
      id: "insertTable",
      icon: "mdi:table-plus",
      label: t("wtbl_insert"),
      rowsLabel: t("wtbl_new_rows"),
      colsLabel: t("wtbl_new_cols"),
      insertLabel: t("wtbl_new_insert"),
      maxRows: MAX_NEW_ROWS,
      maxCols: MAX_NEW_COLS,
      disabled: !canInsert,
    },
    {
      kind: "menu",
      id: "table",
      icon: "mdi:table",
      label: t("wtbl_menu"),
      text: t("wtbl_menu"),
      disabled: !st.inTable,
      options: TABLE_ITEMS.map(([value, icon, key]) => ({ value, icon, label: tableItemLabel(value, key, st, t), disabled: !tableItemEnabled(value, st), groupStart: GROUP_START.has(value) })),
    },
    { kind: "color", id: "tableShade", icon: "mdi:format-color-fill", label: t("wtbl_shade"), value: null, noneLabel: t("wtbl_shade_none"), recentLabel: t("fmt_color_recent"), disabled: !st.inTable },
    { kind: "button", id: "pageBreak", icon: "mdi:format-page-break", label: t("wtbl_page_break"), shortcut: `${modShortcut()}↵`, disabled: !canBreak },
  ];
}

/** The `docx_table_edit` for menu entry (or shading colour) `value` on `target`; null when it does not apply. */
export function tableEdit(id: string, value: string, target: TableTarget): DocxTableEdit | null {
  const { table, rect } = target;
  if (id === "tableShade") {
    const color = value.replace(/^#/, "").toUpperCase();
    return { kind: "setCellShading", table, rect, color: color || null };
  }
  if (id !== "table") return null;
  switch (value) {
    case "rowAbove":
      return { kind: "insertRows", table, at: target.rowRange.row, count: target.rowRange.rows, side: "above" };
    case "rowBelow":
      return { kind: "insertRows", table, at: target.rowRange.row + target.rowRange.rows - 1, count: target.rowRange.rows, side: "below" };
    case "colLeft":
      return { kind: "insertColumns", table, at: rect.col, count: rect.cols, side: "left" };
    case "colRight":
      return { kind: "insertColumns", table, at: rect.col + rect.cols - 1, count: rect.cols, side: "right" };
    case "rowDelete":
      return { kind: "deleteRows", table, at: target.rowRange.row, count: target.rowRange.rows };
    case "colDelete":
      return { kind: "deleteColumns", table, at: target.colRange.col, count: target.colRange.cols };
    case "merge":
      return { kind: "mergeCells", table, rect };
    case "split":
      return { kind: "splitCell", table, row: rect.row, col: rect.col };
    case "tableDelete":
      return { kind: "deleteTable", table };
    case "headerRow":
      // On: the selected rows from the top (at least one); off: none.
      return { kind: "setHeaderRows", table, count: target.headerRows > 0 ? 0 : Math.max(1, target.rowRange.row === 0 ? target.rowRange.rows : 1) };
    default: {
      const preset = value.startsWith("border:") ? value.slice(7) : "";
      return ["all", "outer", "none", "bottom"].includes(preset) ? { kind: "setCellBorders", table, rect, preset: preset as DocxBorderPreset } : null;
    }
  }
}

/** The cell (row, grid column) the caret goes to after `edit` on `target`; null leaves it where it is
 * (shading and borders change nothing the caret stands on). */
export function caretCellAfter(edit: DocxTableEdit, target: TableTarget, result: { rows: number; cols: number }): [number, number] | null {
  const { row, col } = target.rect;
  switch (edit.kind) {
    case "insertRows":
      return [edit.side === "above" ? edit.at : edit.at + 1, col];
    case "deleteRows":
      return [Math.min(edit.at, result.rows - 1), col];
    case "insertColumns":
      return [row, edit.side === "left" ? edit.at : edit.at + 1];
    case "deleteColumns":
      return [row, Math.min(edit.at, result.cols - 1)];
    case "mergeCells":
      return [edit.rect.row, edit.rect.col];
    case "splitCell":
      return [edit.row, edit.col];
    default:
      return null;
  }
}
