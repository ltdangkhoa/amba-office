/**
 * The slides adapter of the shared office format bar: the readout at
 * the caret or selection (`slide_format_readout`) → the bar's controls; a picked control → one
 * `slide_format_text` change; the readout patched at once for a change (the bar answers before
 * the file is read again). Pure functions; `useSlideFormat` wires them to the typing session.
 * Control ids match the Word and Excel bars where they mean the same.
 */
import type { SlideTextKey } from "./slideMessages";
import { cutText } from "amba-office-render";
import { FONTS, type FormatControl } from "../format-bar";
import type { SlideFormatChange, SlideFormatReadout } from "./types";

type T = (key: SlideTextKey, params?: Record<string, string | number>) => string;

const ALIGN: Array<[NonNullable<SlideFormatReadout["align"]>, string, SlideTextKey]> = [
  ["left", "mdi:format-align-left", "fmt_align_left"],
  ["center", "mdi:format-align-center", "fmt_align_center"],
  ["right", "mdi:format-align-right", "fmt_align_right"],
  ["justify", "mdi:format-align-justify", "wfmt_align_justify"],
];

/** The sizes the dropdown offers, points (PowerPoint's own list). */
export const SLIDE_SIZES = [10, 12, 14, 16, 18, 20, 24, 28, 32, 36, 40, 44, 48, 54, 60, 72, 80, 96];
const MIN_PT = 1;
const MAX_PT = 4000;
const MAX_LEVEL = 8;

/** The step of "size −/+": PowerPoint's ladder up to the next listed size, 1 pt where it is between. */
export function stepSize(size: number, dir: 1 | -1): number {
  const ladder = [...SLIDE_SIZES];
  const next = dir > 0 ? ladder.find((s) => s > size) : [...ladder].reverse().find((s) => s < size);
  const v = next ?? (dir > 0 ? Math.min(MAX_PT, size + 8) : Math.max(MIN_PT, size - 1));
  return Math.max(MIN_PT, Math.min(MAX_PT, v));
}

/** The control ids that change characters (they need a word or typed text to apply to). */
export const RUN_IDS = new Set(["font", "size", "sizeUp", "sizeDown", "bold", "italic", "underline", "strike", "fontColor"]);

/** Shown before the first readout. */
const DEFAULT_SIZE = "18";

/** The font list: the theme's heading and body fonts first (as PowerPoint's), then the common ones. */
export function fontOptions(f: SlideFormatReadout | null, t: T): Array<{ value: string; label: string }> {
  const out: Array<{ value: string; label: string }> = [];
  const add = (value: string | null | undefined, hint: string) => {
    if (!value) return;
    const at = out.find((o) => o.value === value);
    if (at) at.label = `${at.label} · ${hint}`;
    else out.push({ value, label: `${value} (${hint})` });
  };
  add(f?.themeMajor, t("slides_fmt_font_heading"));
  add(f?.themeMinor, t("slides_fmt_font_body"));
  for (const x of FONTS) if (!out.some((o) => o.value === x)) out.push({ value: x, label: x });
  return out;
}

/** The bar's controls for the readout `f` (null: not read yet). */
export function slideControls(f: SlideFormatReadout | null, t: T, mod: string): FormatControl[] {
    return [
    { kind: "select", id: "font", label: t("fmt_font"), value: f ? (f.font ?? "") : "", options: fontOptions(f, t), width: 112 },
    { kind: "button", id: "sizeDown", icon: "mdi:format-font-size-decrease", label: t("slides_fmt_size_down"), shortcut: `${mod}[` },
    { kind: "select", id: "size", label: t("fmt_size"), value: f ? (f.size === null ? "" : String(f.size)) : DEFAULT_SIZE, options: SLIDE_SIZES.map((x) => ({ value: String(x), label: String(x) })), width: 44, numeric: true },
    { kind: "button", id: "sizeUp", icon: "mdi:format-font-size-increase", label: t("slides_fmt_size_up"), shortcut: `${mod}]` },
    { kind: "separator", id: "sep-font" },
    { kind: "toggle", id: "bold", icon: "mdi:format-bold", label: t("fmt_bold"), shortcut: `${mod}B`, active: !!f?.bold },
    { kind: "toggle", id: "italic", icon: "mdi:format-italic", label: t("fmt_italic"), shortcut: `${mod}I`, active: !!f?.italic },
    { kind: "toggle", id: "underline", icon: "mdi:format-underline", label: t("fmt_underline"), shortcut: `${mod}U`, active: !!f?.underline },
    { kind: "toggle", id: "strike", icon: "mdi:format-strikethrough-variant", label: t("fmt_strike"), active: !!f?.strike },
    // The file's side can set a colour but not take it away, so "Automatic" is not offered.
    { kind: "color", id: "fontColor", icon: "mdi:format-color-text", label: t("fmt_font_color"), value: f?.color ?? null, noneLabel: t("fmt_color_auto"), recentLabel: t("fmt_color_recent"), required: true },
    { kind: "separator", id: "sep-para" },
    ...ALIGN.map(([a, icon, key]): FormatControl => ({ kind: "toggle", id: `align:${a}`, icon, label: t(key), active: f?.align === a })),
    { kind: "toggle", id: "bullets", icon: "mdi:format-list-bulleted", label: t("wfmt_bullets"), active: !!f?.bullet },
    { kind: "button", id: "indentLess", icon: "mdi:format-indent-decrease", label: t("wfmt_indent_less"), shortcut: mod === "⌘" ? "⇧⇥" : "Shift+Tab", disabled: !f?.level },
    { kind: "button", id: "indentMore", icon: "mdi:format-indent-increase", label: t("wfmt_indent_more"), disabled: (f?.level ?? 0) >= MAX_LEVEL },
  ];
}

/** The change of control `id` (with the picked `value`) for the readout `f`; null when nothing to do. */
export function slideAction(id: string, value: string | undefined, f: SlideFormatReadout | null): SlideFormatChange | null {
  switch (id) {
    case "font":
      return value?.trim() ? { font: cutText(value.trim(), 64) } : null;
    case "size": {
      const n = Number(String(value ?? "").replace(",", "."));
      return Number.isFinite(n) && n >= MIN_PT && n <= MAX_PT ? { size: Math.round(n * 100) } : null;
    }
    case "sizeUp":
    case "sizeDown": {
      const now = f?.size ?? Number(DEFAULT_SIZE);
      return { size: Math.round(stepSize(now, id === "sizeUp" ? 1 : -1) * 100) };
    }
    case "bold":
    case "italic":
    case "underline":
    case "strike":
      // Mixed reads as off: the first press sets it on everything.
      return { [id]: !f?.[id] };
    case "fontColor":
      return value ? { color: value } : null;
    case "bullets":
      return { bullet: !f?.bullet };
    case "indentMore":
      return (f?.level ?? 0) < MAX_LEVEL ? { level: (f?.level ?? 0) + 1 } : null;
    case "indentLess":
      return (f?.level ?? 0) > 0 ? { level: (f?.level ?? 0) - 1 } : null;
    default:
      if (id.startsWith("align:")) {
        const a = id.slice(6);
        return ALIGN.some(([x]) => x === a) ? { align: a as SlideFormatChange["align"] } : null;
      }
      return null;
  }
}

/** The readout after `c`, shown at once while Rust writes (the next read replaces it). */
export function patched(f: SlideFormatReadout | null, c: SlideFormatChange): SlideFormatReadout | null {
  if (!f) return f;
  const out: SlideFormatReadout = { ...f };
  for (const k of ["bold", "italic", "underline", "strike", "bullet"] as const) if (c[k] !== undefined) out[k] = c[k]!;
  if (c.size !== undefined) out.size = c.size / 100;
  if (c.color !== undefined) out.color = c.color;
  if (c.font !== undefined) out.font = c.font;
  if (c.align !== undefined) out.align = c.align;
  if (c.level !== undefined) out.level = c.level;
  return out;
}

/** ⌘B / ⌘I / ⌘U → the control id; ⌘] / ⌘[ → size up / down; null for any other key. */
export function slideKey(e: KeyboardEvent): "bold" | "italic" | "underline" | "sizeUp" | "sizeDown" | null {
  if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return null;
  switch (e.key.toLowerCase()) {
    case "b":
      return "bold";
    case "i":
      return "italic";
    case "u":
      return "underline";
    case "]":
      return "sizeUp";
    case "[":
      return "sizeDown";
    default:
      return null;
  }
}
