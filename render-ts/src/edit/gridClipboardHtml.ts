/**
 * Part of amba-office-render (the source of this module).
 *
 * The HTML flavor of the grid's copy: the copied range as a `<table>` with the cells' shown
 * text, bold / italic / underline, font colour, fill, horizontal alignment, column widths and
 * merges (`colspan` / `rowspan`). It goes on the clipboard next to the TSV text, so a word
 * processor (a page view built on this package, Word, Google Docs) pastes a formatted table,
 * and `blockFromHtml` reads it back. Rows left out of the copy (hidden) are not counted in a
 * merge's `rowspan`.
 */
import type { CellRef } from "../grid/cellSource.js";
import type { Merge } from "../grid/geometry.js";
import { hAlignOf } from "../grid/paintText.js";
import { rgbaToCss } from "../grid/tileCodec.js";

export interface GridHtmlInput {
  /** Sheet row of each copied row. */
  rows: number[];
  firstCol: number;
  lastCol: number;
  /** `refs[i][j]` is the cell of copied row `i`, column `firstCol + j`. */
  refs: Array<Array<CellRef | null>>;
  /** The shown text of each cell (the TSV's, line breaks allowed). */
  texts: string[][];
  /** Merges intersecting the range. */
  merges: Merge[];
  /** Width in px of sheet column `col`. */
  colPx: (col: number) => number;
  /** The copy's name (`GridCopy.id`), written on the table: a paste knows its own copy by it. */
  copy?: string;
}

/** The name of the copy in the HTML of `gridHtml`. */
export const COPY_ID = /<table[^>]*\sdata-grid-copy="([^"]*)"/i;

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

function styleOf(ref: CellRef | null): string {
  if (!ref) return "";
  const s = ref.style;
  const css: string[] = [];
  if (s.bold) css.push("font-weight:700");
  if (s.italic) css.push("font-style:italic");
  if (s.underline !== "none") css.push("text-decoration:underline");
  const color = ref.cell.color ?? s.fontColor;
  if (color !== null && color !== undefined && rgbaToCss(color).slice(0, 7) !== "#000000") css.push(`color:${rgbaToCss(color).slice(0, 7)}`);
  if (s.fill !== null) css.push(`background-color:${rgbaToCss(s.fill).slice(0, 7)}`);
  const align = hAlignOf(ref);
  if (align !== "left" && align !== "fill") css.push(`text-align:${align}`);
  return css.join(";");
}

/** The most columns that HTML lets one `<col>` stand for. */
const MAX_SPAN = 1000;
/** More `<col>` than this are left out: the time WebKit takes for a copy grows with their square. */
const MAX_COL_TAGS = 1000;

/** The widths as `<colgroup>`, one `<col>` for neighbours of one width; empty when there are too many. */
function colgroup(widths: number[]): string {
  const out: string[] = [];
  for (let at = 0; at < widths.length; ) {
    let end = at + 1;
    while (end < widths.length && end - at < MAX_SPAN && widths[end] === widths[at]) end++;
    if (out.length === MAX_COL_TAGS) return "";
    out.push(`<col${end - at > 1 ? ` span="${end - at}"` : ""} style="width:${widths[at]}px">`);
    at = end;
  }
  return `<colgroup>${out.join("")}</colgroup>`;
}

/** The range as HTML (a `<table>`), merges clipped to the range. More than 1,000 different widths in a row are left out. */
export function gridHtml(i: GridHtmlInput): string {
  const cols = Array.from({ length: i.lastCol - i.firstCol + 1 }, (_, j) => i.firstCol + j);
  const firstRow = i.rows[0];
  const lastRow = i.rows[i.rows.length - 1];
  const clip = (m: Merge) => ({ r0: Math.max(m.firstRow, firstRow), r1: Math.min(m.lastRow, lastRow), c0: Math.max(m.firstCol, i.firstCol), c1: Math.min(m.lastCol, i.lastCol) });
  const out: string[] = [`<meta charset="utf-8"><table${i.copy ? ` data-grid-copy="${esc(i.copy)}"` : ""} style="border-collapse:collapse">`, colgroup(cols.map((c) => Math.round(i.colPx(c)))), "<tbody>"];
  i.rows.forEach((row, ri) => {
    out.push("<tr>");
    cols.forEach((col, ci) => {
      let span = "";
      const m = i.merges.find((x) => row >= x.firstRow && row <= x.lastRow && col >= x.firstCol && col <= x.lastCol);
      if (m) {
        const c = clip(m);
        // Only the top-left of the clipped area is written; its other cells are covered.
        const start = i.rows.find((r) => r >= c.r0);
        if (row !== start || col !== c.c0) return;
        const rowspan = i.rows.filter((r) => r >= c.r0 && r <= c.r1).length;
        const colspan = c.c1 - c.c0 + 1;
        if (colspan > 1) span += ` colspan="${colspan}"`;
        if (rowspan > 1) span += ` rowspan="${rowspan}"`;
      }
      const style = styleOf(i.refs[ri]?.[ci] ?? null);
      const text = (i.texts[ri]?.[ci] ?? "").split("\n").map(esc).join("<br>");
      out.push(`<td${span}${style ? ` style="${style}"` : ""}>${text}</td>`);
    });
    out.push("</tr>");
  });
  out.push("</tbody></table>");
  return out.join("");
}
