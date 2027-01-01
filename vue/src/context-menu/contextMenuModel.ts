/**
 * The rules of a context menu, without its drawing: where a flyout goes, the safe triangle toward
 * an open submenu, and the regrouping of a sheet's flat cell items into sections.
 */

import { modKey } from "../format-bar/formatBar";

/** One entry of a context menu. */
export interface ContextMenuItem {
  id: string;
  label: string;
  icon?: string;
  disabled?: boolean;
  /** Why the item is off, for its tooltip. */
  hint?: string;
  /** Shown with a check mark (the current choice of a submenu). */
  checked?: boolean;
  /** A submenu: the item opens these instead of running. */
  children?: ContextMenuItem[];
  /** Right-aligned shortcut hint. */
  shortcut?: string;
  /** A separator above this item. */
  separatorBefore?: boolean;
  /** The item belongs to a block of the host's own (its assistant) instead of the top level. */
  section?: "agent" | "ask";
  /** Called by the host after the menu has closed. */
  run(): void;
}

export interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface FlyoutPlacement {
  x: number;
  y: number;
  /** The side the flyout opens to; `left` when the right had no room. */
  side: "right" | "left";
}

const EDGE_PAD = 8;

/** Where a submenu of `size` goes beside its parent row `anchor`, inside the viewport. */
export function flyoutPlacement(anchor: Box, size: { w: number; h: number }, vp: { w: number; h: number }): FlyoutPlacement {
  let side: "right" | "left" = "right";
  let x = anchor.right - 2;
  if (x + size.w > vp.w - EDGE_PAD) {
    side = "left";
    x = anchor.left - size.w + 2;
  }
  x = Math.max(EDGE_PAD, Math.min(x, vp.w - size.w - EDGE_PAD));
  // The first row lines up with the parent row; no room below flips it up (last row on the parent row).
  let y = anchor.top - 6;
  if (y + size.h > vp.h - EDGE_PAD) y = anchor.bottom + 6 - size.h;
  y = Math.max(EDGE_PAD, Math.min(y, vp.h - size.h - EDGE_PAD));
  return { x, y, side };
}

type Pt = { x: number; y: number };

function inTriangle(p: Pt, a: Pt, b: Pt, c: Pt): boolean {
  const sign = (p1: Pt, p2: Pt, p3: Pt) => (p1.x - p3.x) * (p2.y - p3.y) - (p2.x - p3.x) * (p1.y - p3.y);
  const d1 = sign(p, a, b);
  const d2 = sign(p, b, c);
  const d3 = sign(p, c, a);
  return !((d1 < 0 || d2 < 0 || d3 < 0) && (d1 > 0 || d2 > 0 || d3 > 0));
}

/**
 * The safe triangle: the pointer moves from `prev` toward the open submenu `sub` (its near edge
 * on `side`); while `cur` stays inside the triangle prev, near-top, near-bottom the submenu stays.
 */
export function inSafeTriangle(prev: Pt, cur: Pt, sub: Box, side: "right" | "left"): boolean {
  const edge = side === "right" ? sub.left : sub.right;
  return inTriangle(cur, prev, { x: edge, y: sub.top }, { x: edge, y: sub.bottom });
}

/** The names of the submenus `groupCellMenu` makes. */
export interface CellMenuLabels {
  pasteSpecial: string;
  insert: string;
  delete: string;
  sortFilter: string;
  freeze: string;
  /** The Format submenu. */
  format: string;
  /** The submenu holding the rarely used rows (find, edit cell, tidy). */
  more: string;
  /** The number format group inside Format. */
  numberFormat: string;
}

/**
 * Regroups the flat spreadsheet cell items (every id kept) like Excel / Google Sheets: clipboard
 * (Cut, Copy, Paste and Paste special), Insert and Delete submenus with Clear contents, the
 * Format submenu, Comment and Link, sort & filter and freeze submenus, a More submenu for the
 * rarely used rows (find, edit cell, export PDF, tidy), the rest, and the agent review and cell history
 * items last (a host puts them into a section of its own).
 */
export function groupCellMenu(items: ContextMenuItem[], l: CellMenuLabels): ContextMenuItem[] {
  const mod = modKey();
  const byId = new Map(items.map((i) => [i.id, i] as const));
  const used = new Set<string>();
  const take = (ids: string[]): ContextMenuItem[] =>
    ids.flatMap((id) => {
      const it = byId.get(id);
      if (!it || used.has(id)) return [];
      used.add(id);
      return [it];
    });
  const sub = (id: string, label: string, icon: string, kids: ContextMenuItem[]): ContextMenuItem[] => (kids.length ? [{ id, label, icon, children: kids, run: () => {} }] : []);
  const hint = (list: ContextMenuItem[], shortcuts: Record<string, string>) => list.map((i) => (shortcuts[i.id] ? { ...i, shortcut: shortcuts[i.id] } : i));
  const sep = (list: ContextMenuItem[]): ContextMenuItem[] => (list.length ? [{ ...list[0], separatorBefore: true }, ...list.slice(1)] : list);
  const startsGroup = (list: ContextMenuItem[], id: string): ContextMenuItem[] => list.map((i) => (i.id === id ? { ...i, separatorBefore: true } : i));

  const clipboard = [
    ...hint(take(["cut"]), { cut: `${mod}X` }),
    ...hint(take(["copy"]), { copy: `${mod}C` }),
    ...take(["copy-values"]),
    ...hint(take(["paste"]), { paste: `${mod}V` }),
    ...sub("paste-special", l.pasteSpecial, "mdi:clipboard-arrow-down-outline", take(["paste-values"])),
  ];
  // Of a selection with a number that is stored as text.
  const numberText = take(["number-convert", "number-ignore"]);
  const structure = [
    ...sub("insert-menu", l.insert, "mdi:table-plus", [
      ...take(["insert-cells", "insert-rows-above", "insert-rows-below", "insert-cols-left", "insert-cols-right"]),
      // An Excel table's own rows and columns, below a separator as in Excel;
      // outside a table, Insert ▸ Table….
      ...sep(hint(take(["table-create", "table-rows-above", "table-rows-below", "table-cols-left", "table-cols-right"]), { "table-create": `${mod}T` })),
    ]),
    ...sub("delete-menu", l.delete, "mdi:table-remove", [...take(["delete-cells", "delete-rows", "delete-cols"]), ...sep(take(["table-rows-delete", "table-cols-delete"]))]),
    // Inside a table: its Table Design submenu.
    ...take(["table-design-menu"]),
    ...take(["clear-contents"]),
    // Of selected rows or columns.
    ...take(["hide-lines", "show-rows", "show-cols"]),
  ];
  const numbers = sub("number-menu", l.numberFormat, "mdi:numeric", take(["fmt-general", "fmt-number", "fmt-accounting", "fmt-accounting2", "fmt-percent", "fmt-currency-vnd", "fmt-currency-usd", "fmt-date", "fmt-text"]));
  const styles = startsGroup(hint(take(["fmt-bold", "fmt-italic", "fmt-underline"]), { "fmt-bold": `${mod}B`, "fmt-italic": `${mod}I`, "fmt-underline": `${mod}U` }), "fmt-bold");
  const cells = startsGroup(take(["fmt-merge", "fmt-unmerge"]), "fmt-merge");
  const align = startsGroup(take(["fmt-align"]), "fmt-align");
  const clear = startsGroup(take(["fmt-clear"]), "fmt-clear");
  const format = sub("format-menu", l.format, "mdi:format-paint", [...numbers, ...styles, ...align, ...cells, ...clear]);
  const notes = hint(take(["comment", "link"]), { link: `${mod}K` });
  const data = [
    ...sub("sort-filter-menu", l.sortFilter, "mdi:sort", take(["sort-asc", "sort-desc", "sort-custom", "filter-toggle", "filter-by-cell", "filter-reapply", "filter-clear-all"])),
    ...sub("freeze-menu", l.freeze, "mdi:snowflake", take(["freeze-at", "freeze-row", "freeze-col", "unfreeze"])),
  ];
  const rare = hint(take(["find", "edit-cell", "pivot-create", "export-pdf", "tidy-file"]), { find: `${mod}F`, "edit-cell": "F2" });
  // One row alone would only hide behind a submenu: it stays on the top level.
  const more = rare.length === 1 ? rare : sub("more-menu", l.more, "mdi:dots-horizontal", rare);
  const agent = take(["agent-accept", "agent-undo", "cell-history", "place-history"]).map((i) => ({ ...i, section: "agent" as const }));
  const rest = items.filter((i) => !used.has(i.id));
  return [...clipboard, ...sep(numberText), ...sep(structure), ...sep(format), ...sep(notes), ...sep([...data, ...more]), ...sep(rest), ...agent];
}
