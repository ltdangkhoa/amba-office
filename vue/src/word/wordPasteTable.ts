/**
 * A pasted spreadsheet range as a Word table: the clipboard's HTML `<table>` (this package's grid,
 * Excel, Google Sheets, Numbers) or, without HTML, TSV text of at least two rows and two
 * columns. The cells keep their shown text, bold / italic / underline, font colour, fill,
 * horizontal alignment and merges (`colSpan` / `rowSpan`); column widths go in proportion.
 * Plain text that is not such a range returns null (the paste then types it as text).
 */
import { blockFromClipboard, type PasteBlock } from "amba-office-render";
import type { DocxPasteCell, DocxPastedTable } from "./types";

/** The host's limits (`owner_table`: rows, columns). */
export const MAX_PASTE_ROWS = 500;
export const MAX_PASTE_COLS = 63;

export type PasteTableResult = { table: DocxPastedTable } | { tooBig: true } | null;

function cellsOf(block: PasteBlock): DocxPasteCell[][] {
  // A merge's other cells are covered by its top-left: they are not listed.
  const covered = (r: number, c: number) => block.merges.some((m) => r >= m.firstRow && r <= m.lastRow && c >= m.firstCol && c <= m.lastCol && (r !== m.firstRow || c !== m.firstCol));
  return block.cells.map((row, r) => {
    const out: DocxPasteCell[] = [];
    row.forEach((cell, c) => {
      if (!cell || covered(r, c)) return;
      const st = cell.style ?? {};
      const m = block.merges.find((x) => x.firstRow === r && x.firstCol === c);
      const pc: DocxPasteCell = { text: cell.value };
      if (st.bold) pc.bold = true;
      if (st.italic) pc.italic = true;
      if (st.underline) pc.underline = true;
      if (st.font_color) pc.color = st.font_color;
      if (st.fill) pc.fill = st.fill;
      if (st.align === "left" || st.align === "center" || st.align === "right" || st.align === "justify") pc.align = st.align;
      if (m && m.lastCol > m.firstCol) pc.colSpan = m.lastCol - m.firstCol + 1;
      if (m && m.lastRow > m.firstRow) pc.rowSpan = m.lastRow - m.firstRow + 1;
      out.push(pc);
    });
    return out;
  });
}

/** The table a clipboard (`html`, `text`) holds, or null when it is not a cell range. */
export function pastedTableOf(html: string | null | undefined, text: string | null | undefined, locale = "en"): PasteTableResult {
  const block = blockFromClipboard(html, text, locale, true);
  if (!block) return null;
  // TSV needs a grid of at least 2 x 2 (a tab or a line break alone is just text); an HTML table, 2 cells.
  if (block.styled ? block.rows * block.cols < 2 : block.rows < 2 || block.cols < 2) return null;
  if (block.rows > MAX_PASTE_ROWS || block.cols > MAX_PASTE_COLS) return { tooBig: true };
  const table: DocxPastedTable = { rows: cellsOf(block) };
  if (block.colWidths) table.colWidths = block.colWidths;
  return { table };
}
