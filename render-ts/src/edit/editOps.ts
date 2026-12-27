/**
 * The grid's edit operations wired together, headless: which key goes to paste, row/column
 * structure or the format bar, the cut rules, and the right-click entries (paste, paste values,
 * then the host's structure entries, then the format entries).
 *
 * Keys, Ctrl or ⌘ alike on every platform:
 * - ⌘V / ⌘⇧V paste / paste values (the default is left so the native `paste` event fires);
 * - ⌘⇧= (or ⌘+) inserts, ⌘- deletes rows or columns;
 * - ⌘B / ⌘I / ⌘U bold, italic, underline; ⌘⇧! number, ⌘⇧# date, ⌘⇧$ accounting, ⌘⇧% percent;
 * - Esc drops a cut mark (and goes on to the host's other Esc handlers).
 *
 * The paste flow, the structure edits and the format bar stay separate pieces with their own
 * `handleKey`; this module only routes a key to the one that owns it, in the order the grid
 * asks them. Framework-free: menu labels are keys for the host to translate.
 */
import type { StructureAction } from "./editTransport.js";
import { structureKeyAction } from "./structureEdit.js";

/** The modifier state and key of a keyboard event (a DOM `KeyboardEvent` fits). */
export interface EditOpsKey {
  key: string;
  /** The physical key: shifted digits are matched by it on layouts where `key` is not the symbol. */
  code?: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  /** The key is held: a refused action says so once, not at every repeat. */
  repeat?: boolean;
  preventDefault(): void;
}

/** A number format preset of the format bar's keys. */
export type EditOpsNumberKey = "number" | "date" | "accounting" | "percent";

/** What a key asks of the edit operations; null when it is none of theirs. */
export type EditOpsKeyAction =
  | { op: "escape" }
  | { op: "format"; id: "bold" | "italic" | "underline" }
  | { op: "format"; id: "number"; preset: EditOpsNumberKey }
  | { op: "paste"; valuesOnly: boolean }
  | { op: "structure"; action: StructureAction };

/**
 * The format bar's key: ⌘B, ⌘I, ⌘U, and the shifted digits ⌘⇧1 / 3 / 4 / 5 (by `key` or by
 * `code`). `[id, preset]`, or null.
 */
export function formatKeyAction(e: Omit<EditOpsKey, "preventDefault">): ["bold" | "italic" | "underline"] | ["number", EditOpsNumberKey] | null {
  if (!(e.ctrlKey || e.metaKey) || e.altKey) return null;
  if (!e.shiftKey) {
    const k = e.key.toLowerCase();
    return k === "b" ? ["bold"] : k === "i" ? ["italic"] : k === "u" ? ["underline"] : null;
  }
  // Shifted digits: the key gives the symbol on most layouts, the code the digit everywhere.
  if (e.key === "!" || e.code === "Digit1") return ["number", "number"];
  if (e.key === "#" || e.code === "Digit3") return ["number", "date"];
  if (e.key === "$" || e.code === "Digit4") return ["number", "accounting"];
  if (e.key === "%" || e.code === "Digit5") return ["number", "percent"];
  return null;
}

/**
 * The edit operation a key belongs to, or null. The groups never overlap, so the order the host
 * asks them in only matters for Esc (a cut mark and the format painter both let go).
 */
export function editOpsKeyAction(e: Omit<EditOpsKey, "preventDefault">): EditOpsKeyAction | null {
  if (e.key === "Escape") return { op: "escape" };
  const f = formatKeyAction(e);
  if (f) return f[0] === "number" ? { op: "format", id: "number", preset: f[1] } : { op: "format", id: f[0] };
  const mod = e.ctrlKey || e.metaKey;
  if (mod && !e.altKey && e.key.toLowerCase() === "v") return { op: "paste", valuesOnly: e.shiftKey };
  const action = structureKeyAction(e);
  return action ? { op: "structure", action } : null;
}

/** The shortcut of an edit operation as shown in a tooltip or a menu: ⌘ glyphs on a Mac, Ctrl+ elsewhere. */
export function editOpsShortcut(action: EditOpsKeyAction, mac: boolean): string | null {
  const keys = ((): { shift: boolean; key: string } | null => {
    switch (action.op) {
      case "paste":
        return { shift: action.valuesOnly, key: "V" };
      case "structure":
        return action.action === "insert" ? { shift: true, key: "=" } : { shift: false, key: "-" };
      case "format":
        if (action.id === "number") return { shift: true, key: { number: "1", date: "3", accounting: "4", percent: "5" }[action.preset] };
        return { shift: false, key: action.id[0].toUpperCase() };
      default:
        return null;
    }
  })();
  if (!keys) return null;
  return mac ? `⌘${keys.shift ? "⇧" : ""}${keys.key}` : `Ctrl+${keys.shift ? "Shift+" : ""}${keys.key}`;
}

/** Whether a cut may be marked now: an editable file, not read-only, no cell editor open. */
export function canCut(s: { editable: boolean; readOnly: boolean; editing: boolean }): boolean {
  return s.editable && !s.readOnly && !s.editing;
}

/** A format bar action a menu entry applies (a structural subset of the host's format action). */
export type EditOpsFormatAction = { kind: "style"; style: { num_format: string } } | { kind: "merge" } | { kind: "unmerge" };

/** A number format preset of the cell menu. */
export type EditOpsNumberPreset = "general" | "number" | "accounting" | "accounting2" | "percent" | "date" | "text";

/** The menu labels' keys. */
export type EditOpsMenuKey =
  | "canvas_menu_paste"
  | "canvas_menu_paste_values"
  | "fmt_num_general"
  | "fmt_num_number"
  | "fmt_num_accounting"
  | "fmt_num_accounting2"
  | "fmt_num_percent"
  | "ctx_fmt_currency_vnd"
  | "ctx_fmt_currency_usd"
  | "fmt_num_date"
  | "fmt_num_text"
  | "fmt_bold"
  | "fmt_italic"
  | "fmt_underline"
  | "fmt_merge"
  | "fmt_unmerge"
  | "fmt_clear";

/** One right-click entry; the host translates `labelKey`. */
export interface EditOpsMenuEntry {
  id: string;
  labelKey: EditOpsMenuKey;
  icon?: string;
  checked?: boolean;
  disabled: boolean;
  run(): void;
}

/** The pieces the edit operations route to (the host's paste flow, structure edits and format bar). */
export interface EditOpsOptions {
  paste: {
    /** ⌘V / ⌘⇧V; true when handled (the default is left for the `paste` event). */
    handleKey(e: EditOpsKey): boolean;
    /** Drops the cut mark; true when there was one. */
    cancelCut(): boolean | void;
    paste(valuesOnly: boolean): unknown;
  };
  structure: {
    /** ⌘⇧= / ⌘-; true when handled (the default is then prevented here). */
    handleKey(e: EditOpsKey): boolean;
  };
  format: {
    /** The format bar's keys and Esc (the painter); true when handled (it prevents the default itself). */
    handleKey(e: EditOpsKey): boolean;
    /** Runs a format bar control by id (`number` with its preset, `bold`, `italic`, `clear`). */
    run(id: string, value?: string): unknown;
    /** Applies one format action to the selection. */
    apply(action: EditOpsFormatAction): unknown;
    /** The active cell's bold and italic (the menu ticks them). */
    current(): { bold?: boolean; italic?: boolean; underline?: boolean } | null | undefined;
  };
  /** Whether the file may be edited at all (no entries otherwise). */
  editable: () => boolean;
  /** Read-only for now: the entries show but are disabled. */
  readOnly: () => boolean;
}

export interface EditOps {
  /** Grid keys; true when handled (a paste key leaves the default so the `paste` event fires). */
  handleKey(e: EditOpsKey): boolean;
  /** The format entries of the cell menu: number formats, bold, italic, merge, clear formats. */
  formatMenu(disabled: boolean): EditOpsMenuEntry[];
  /** Paste and paste values; then the format entries. The host puts its structure entries between them (`menu(structure)`). */
  menu<T = never>(structure?: T[]): Array<EditOpsMenuEntry | T>;
}

/** The currency codes of the cell menu: the dong after the amount, the dollar before it. */
export const EDIT_OPS_CURRENCY_CODES = { vnd: '#,##0\\ "₫"', usd: "$#,##0.00" } as const;

export function createEditOps(o: EditOpsOptions): EditOps {
  function handleKey(e: EditOpsKey): boolean {
    const a = editOpsKeyAction(e);
    if (!a) return false;
    switch (a.op) {
      case "escape":
        // Esc drops a cut mark and the format painter, and still reaches the other Esc handlers.
        o.paste.cancelCut();
        o.format.handleKey(e);
        return false;
      case "format":
        return o.format.handleKey(e);
      case "paste":
        return o.paste.handleKey(e);
      case "structure":
        if (!o.structure.handleKey(e)) return false;
        e.preventDefault();
        return true;
    }
  }

  function formatMenu(disabled: boolean): EditOpsMenuEntry[] {
    const f = o.format.current();
    const number = (id: string, preset: EditOpsNumberPreset, labelKey: EditOpsMenuKey): EditOpsMenuEntry => ({ id, labelKey, disabled, run: () => void o.format.run("number", preset) });
    const code = (id: string, labelKey: EditOpsMenuKey, num_format: string): EditOpsMenuEntry => ({
      id,
      labelKey,
      disabled,
      run: () => void o.format.apply({ kind: "style", style: { num_format } }),
    });
    return [
      number("fmt-general", "general", "fmt_num_general"),
      number("fmt-number", "number", "fmt_num_number"),
      number("fmt-accounting", "accounting", "fmt_num_accounting"),
      number("fmt-accounting2", "accounting2", "fmt_num_accounting2"),
      number("fmt-percent", "percent", "fmt_num_percent"),
      code("fmt-currency-vnd", "ctx_fmt_currency_vnd", EDIT_OPS_CURRENCY_CODES.vnd),
      code("fmt-currency-usd", "ctx_fmt_currency_usd", EDIT_OPS_CURRENCY_CODES.usd),
      number("fmt-date", "date", "fmt_num_date"),
      number("fmt-text", "text", "fmt_num_text"),
      { id: "fmt-bold", labelKey: "fmt_bold", icon: "mdi:format-bold", checked: !!f?.bold, disabled, run: () => void o.format.run("bold") },
      { id: "fmt-italic", labelKey: "fmt_italic", icon: "mdi:format-italic", checked: !!f?.italic, disabled, run: () => void o.format.run("italic") },
      { id: "fmt-underline", labelKey: "fmt_underline", icon: "mdi:format-underline", checked: !!f?.underline, disabled, run: () => void o.format.run("underline") },
      { id: "fmt-merge", labelKey: "fmt_merge", icon: "mdi:table-merge-cells", disabled, run: () => void o.format.apply({ kind: "merge" }) },
      { id: "fmt-unmerge", labelKey: "fmt_unmerge", icon: "mdi:table-split-cell", disabled, run: () => void o.format.apply({ kind: "unmerge" }) },
      { id: "fmt-clear", labelKey: "fmt_clear", icon: "mdi:format-clear", disabled, run: () => void o.format.run("clear") },
    ];
  }

  function menu<T = never>(structure: T[] = []): Array<EditOpsMenuEntry | T> {
    if (!o.editable()) return [];
    const disabled = !o.editable() || o.readOnly();
    return [
      { id: "paste", labelKey: "canvas_menu_paste", icon: "mdi:content-paste", disabled, run: () => void o.paste.paste(false) },
      { id: "paste-values", labelKey: "canvas_menu_paste_values", icon: "mdi:clipboard-arrow-down-outline", disabled, run: () => void o.paste.paste(true) },
      ...structure,
      ...formatMenu(disabled),
    ];
  }

  return { handleKey, formatMenu, menu };
}
