/**
 * Where a pasted spreadsheet range goes in the Word page view, from the caret or selection
 * and the layout's tables (`allTables`: the body's and those of headers and footers). Pure.
 *
 * - caret outside tables: a new table at the caret (`insert`);
 * - caret in a table cell, or a selection inside one cell: the range fills the table from that
 *   cell on (`fill`, "overwrite cells": rows are added at the bottom, extra columns are left out);
 * - a selection outside tables: the selected text is removed and the table takes its place
 *   (`replace`, one write);
 * - a selection that starts or ends in a table, runs across cells, or crosses a whole table:
 *   the clipboard is left to the text paste (`text`).
 */
import type { DocxTableMap } from "./types";
import { cellOfParagraph, tableTarget } from "./tableTarget";

export interface PasteEnd {
  paragraph: number;
  offset: number;
}

export type PasteRoute =
  | { kind: "insert" }
  | { kind: "fill"; table: number; row: number; col: number; part?: string }
  | { kind: "replace"; from: PasteEnd; to: PasteEnd }
  | { kind: "text" };

/** Whether any body table has a paragraph between `from` and `to` (layout paragraph ids). */
function crossesTable(tables: DocxTableMap[] | undefined, from: number, to: number): boolean {
  return (tables ?? []).some((t) => t.cells.some((c) => c.last >= from && c.first <= to));
}

/** The cell (table, row, column) paragraph `p` is in, null outside tables. */
function cellAt(tables: DocxTableMap[] | undefined, p: number): { table: number; row: number; col: number; part?: string } | null {
  const t = tableTarget(tables, p);
  return t ? { table: t.table, row: t.rect.row, col: t.rect.col, ...(t.part ? { part: t.part } : {}) } : null;
}

/** `selection` is the page selection in document order (null when collapsed), `caret` the caret paragraph. */
export function routePaste(tables: DocxTableMap[] | undefined, caret: number | null, selection: [PasteEnd, PasteEnd] | null): PasteRoute {
  if (selection) {
    const [f, t] = selection;
    const a = cellOfParagraph(tables, f.paragraph);
    const b = cellOfParagraph(tables, t.paragraph);
    if (!a && !b) return crossesTable(tables, f.paragraph, t.paragraph) ? { kind: "text" } : { kind: "replace", from: f, to: t };
    if (a && b && a.table === b.table && a.cell === b.cell) {
      const c = cellAt(tables, f.paragraph);
      return c ? { kind: "fill", ...c } : { kind: "text" };
    }
    return { kind: "text" };
  }
  const c = caret === null ? null : cellAt(tables, caret);
  return c ? { kind: "fill", ...c } : { kind: "insert" };
}
