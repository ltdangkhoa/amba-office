/**
 * The office format bar model: one toolbar pattern for sheets, Word pages and slides. The bar
 * only draws controls and reports what the user picked; a per-app adapter turns its file's
 * format readout into `FormatControl`s and a picked control (`run(id, value)`) into that app's
 * host command. Formatting itself is done by the core.
 *
 * Controls marked `secondary` move into the bar's "more" menu when it is narrow.
 */

import type { Component } from "vue";

/** One entry of a `select` or `menu` control. */
export interface FormatOption {
  value: string;
  label: string;
  icon?: string;
  /** Shown checked (the readout's current value). */
  active?: boolean;
  /** A small sample of the option's look (cell styles). */
  preview?: { bold?: boolean; color?: string | null; fill?: string | null; underlined?: boolean };
  /** Starts a new group (a separator line before it). */
  groupStart?: boolean;
  /** Shown greyed and not pickable (a table action that does not apply here). */
  disabled?: boolean;
  /** The test id instead of `fb-<control>-<value>`. */
  testid?: string;
}

interface Base {
  id: string;
  /** Tooltip and accessible name. */
  label: string;
  /** Shown after the label in the tooltip, e.g. `⌘B`. */
  shortcut?: string;
  disabled?: boolean;
  /** Goes into the "more" menu when the bar is narrow. */
  secondary?: boolean;
  /** A double-click runs the control with this value (the format painter's lock). */
  dblValue?: string;
  /**
   * When a one-row bar gets too narrow: the lowest number goes into the "more" menu first, controls with the
   * same number together, those without one before them. `false`: never.
   */
  fold?: number | false;
  /** The test id instead of `fb-<id>`; that of a `grid` starts those of its cells (`<testid>-2x3`). */
  testid?: string;
}

export type FormatControl =
  | (Base & { kind: "toggle"; icon: string; active: boolean })
  | (Base & { kind: "button"; icon: string; active?: boolean })
  /** A combobox: pick from `options` or type a value (font family, size). */
  | (Base & { kind: "select"; value: string; options: FormatOption[]; width: number; numeric?: boolean })
  /** A colour button: the icon underlined in the current colour, a palette, recent colours. `required`: no colour is not among the choices. */
  | (Base & { kind: "color"; icon: string; value: string | null; noneLabel: string; recentLabel: string; required?: boolean })
  /** A dropdown of options; `icon` is the button. */
  | (Base & { kind: "menu"; icon: string; options: FormatOption[]; text?: string })
  /** A size picker (insert table): a hover grid of up to `GRID_ROWS` x `GRID_COLS` and two number fields up to `maxRows` x `maxCols`; the run value is `"<rows>x<cols>"`. */
  | (Base & { kind: "grid"; icon: string; rowsLabel: string; colsLabel: string; insertLabel: string; maxRows: number; maxCols: number })
  /** A control the host draws itself: `component`, or the bar's `control-<id>` slot (the sheet's zoom). */
  | (Base & { kind: "custom"; component?: Component })
  | { kind: "separator"; id: string; secondary?: boolean };

/** The picker grid of a `grid` control (like Word and Google Docs: 10 rows, 8 columns). */
export const GRID_ROWS = 10;
export const GRID_COLS = 8;

/** Excel's theme-like colour rows plus its standard colours, `RRGGBB`. */
export const PALETTE: string[][] = [
  ["FFFFFF", "000000", "E7E6E6", "44546A", "4472C4", "ED7D31", "A5A5A5", "FFC000", "5B9BD5", "70AD47"],
  ["F2F2F2", "7F7F7F", "D0CECE", "D6DCE4", "D9E2F3", "FBE5D6", "EDEDED", "FFF2CC", "DEEBF6", "E2EFDA"],
  ["D9D9D9", "595959", "AEAAAA", "ADB9CA", "B4C6E7", "F8CBAD", "DBDBDB", "FFE699", "BDD7EE", "C6E0B4"],
  ["BFBFBF", "404040", "757171", "8497B0", "8EAADB", "F4B183", "C9C9C9", "FFD966", "9DC3E6", "A9D08E"],
  ["C00000", "FF0000", "FFC000", "FFFF00", "92D050", "00B050", "00B0F0", "0070C0", "002060", "7030A0"],
];

/** Fonts offered in the font list (the Office families with bundled metric twins first); any name can be typed. */
export const FONTS = ["Calibri", "Calibri Light", "Cambria", "Arial", "Times New Roman", "Tahoma", "Verdana", "Courier New", "Helvetica", "Segoe UI"];
/** Font sizes offered in the size list (points); any size can be typed. */
export const SIZES = [8, 9, 10, 11, 12, 13, 14, 16, 18, 20, 24, 28, 36, 48, 72];

export const RECENT_LIMIT = 8;
/** localStorage key of the recent colours (kept as it was, so existing lists carry over). */
const RECENT_KEY = "amba_format_recent_colors";

/** `color` first in `list`, without duplicates, at most `RECENT_LIMIT`. */
export function pushRecent(list: string[], color: string): string[] {
  const c = color.toUpperCase();
  return [c, ...list.filter((x) => x !== c)].slice(0, RECENT_LIMIT);
}

/** Recent colours of this viewer (a per-viewer convenience; empty when storage is blocked). */
export function loadRecent(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string" && /^[0-9A-F]{6}$/i.test(x)).slice(0, RECENT_LIMIT) : [];
  } catch {
    return [];
  }
}

export function saveRecent(list: string[]) {
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(list));
  } catch {
    // storage unavailable: kept for this session only
  }
}

/** The bar's split at a width: controls shown inline and those in the "more" menu. */
export function splitControls(controls: FormatControl[], narrow: boolean): { inline: FormatControl[]; more: FormatControl[] } {
  if (!narrow) return { inline: controls, more: [] };
  return { inline: controls.filter((c) => !c.secondary), more: controls.filter((c) => c.secondary && c.kind !== "separator") };
}

/** Width of a separator (1px + 3px margins) and the flex gap, as the bar lays them out. */
export const SEP_WIDTH = 7;
export const ITEM_GAP = 1;
/** Width assumed for a control that has not been measured yet (an icon button). */
export const GUESS_WIDTH = 26;

/**
 * The bar's split when it must fit one row (`fit` mode): controls stay inline in order while
 * they fit in `avail` px, the rest go to the "more" menu, so the right end overflows first.
 * `widths` are the measured widths by control id; `moreWidth` is the "more" button. A separator
 * never ends the inline run and never goes into the menu.
 */
export function fitControls(controls: FormatControl[], widths: Record<string, number>, avail: number, moreWidth = 26): { inline: FormatControl[]; more: FormatControl[] } {
  const w = (c: FormatControl) => (c.kind === "separator" ? SEP_WIDTH : (widths[c.id] ?? GUESS_WIDTH)) + ITEM_GAP;
  const total = controls.reduce((n, c) => n + w(c), 0);
  if (total - ITEM_GAP <= avail) return { inline: controls, more: [] };
  const budget = avail - moreWidth - ITEM_GAP;
  let used = 0;
  let cut = 0;
  while (cut < controls.length && used + w(controls[cut]) <= budget) used += w(controls[cut++]);
  const inline = controls.slice(0, cut);
  while (inline.length && inline[inline.length - 1].kind === "separator") inline.pop();
  return { inline, more: controls.slice(cut).filter((c) => c.kind !== "separator") };
}

/** `controls` without a separator at either end and without two in a row. */
export function tidySeparators(controls: FormatControl[]): FormatControl[] {
  const out: FormatControl[] = [];
  for (const c of controls) if (c.kind !== "separator" || (out.length && out[out.length - 1].kind !== "separator")) out.push(c);
  if (out[out.length - 1]?.kind === "separator") out.pop();
  return out;
}

/** Like `fitControls`, for controls that say in which order they fold (`fold`). Both parts keep the order of the bar. */
export function foldControls(controls: FormatControl[], widths: Record<string, number>, avail: number, moreWidth = 26): { inline: FormatControl[]; more: FormatControl[] } {
  const w = (c: FormatControl) => (c.kind === "separator" ? SEP_WIDTH : (widths[c.id] ?? GUESS_WIDTH)) + ITEM_GAP;
  const wide = (list: FormatControl[]) => list.reduce((n, c) => n + w(c), -ITEM_GAP);
  const order = (c: FormatControl) => (c.kind === "separator" ? false : (c.fold ?? -1));
  let inline = controls;
  while (wide(inline) > avail - (inline === controls ? 0 : moreWidth + ITEM_GAP)) {
    const last = inline.filter((c) => order(c) !== false).sort((a, b) => Number(order(a)) - Number(order(b)));
    const next = last.filter((c) => order(c) === order(last[0]));
    if (!next.length) break;
    // Those that do not say go one by one, the right end first.
    const gone = order(next[0]) === -1 ? next.slice(-1) : next;
    inline = tidySeparators(inline.filter((c) => !gone.includes(c)));
  }
  return { inline, more: controls.filter((c) => c.kind !== "separator" && !inline.includes(c)) };
}

/** The shared format keys of every office view: ⌘B / ⌘I / ⌘U (Ctrl elsewhere) → the control id. */
export function officeKey(e: KeyboardEvent): "bold" | "italic" | "underline" | null {
  if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return null;
  const k = e.key.toLowerCase();
  return k === "b" ? "bold" : k === "i" ? "italic" : k === "u" ? "underline" : null;
}

/** ⌘ on macOS, Ctrl elsewhere, for tooltips. */
export function modKey(): string {
  const p = typeof navigator !== "undefined" ? navigator.platform || navigator.userAgent : "";
  return /mac|iphone|ipad/i.test(p) ? "⌘" : "Ctrl+";
}
