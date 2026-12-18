/**
 * Column and row resizing of a grid, the pure part: the boundary under the pointer in the
 * headers, Excel's pixel ↔ width conversions, the columns or rows a resize applies to, column
 * AutoFit from the cells' displayed text, and the sheet layout with new sizes painted before the
 * reload lands.
 *
 * Widths: Excel's dialog shows `trunc((px − 5) / MDW × 100 + 0.5) / 100` characters for a
 * column of `px` pixels (64 px → 8.43) and stores `trunc((chars × MDW + 5) / MDW × 256) / 256`
 * (8.43 → 9.140625), which `colWidthPx` paints as the same `px`. Heights: points are
 * `px × 72 / 96` (20 px → 15 pt), which `rowHeightPx` paints back as `px`.
 */
import { colWidthPx, rowHeightPx, type SheetAxisRun } from "../grid/sheetLayout.js";
import type { TileStyle } from "../grid/tileCodec.js";
import { MDW_PX, neededWidth } from "../grid/cellFit.js";
import { INDENT_PX } from "../grid/textLayout.js";
import type { CellRef, CellSource } from "../grid/cellSource.js";
import { cellText } from "../grid/paintText.js";
import type { CellRect, Hit, ViewState } from "../grid/geometry.js";
import { SHEET_COLS, SHEET_ROWS } from "./structureEdit.js";

/** Pixels on each side of a header boundary that grab it. */
export const GRIP_PX = 3;
/** Pixels past a hidden boundary that still grab the hidden column (row). */
export const HIDDEN_GRIP_PX = 5;
/** Excel's widest column (255 characters) and tallest row (409 pt), pixels. */
export const MAX_COL_PX = colWidthPx(255);
export const MAX_ROW_PX = rowHeightPx(409);
/** Columns plus rows one resize may write (the engine's limit). */
export const MAX_RESIZE = 20_000;

export type ResizeAxis = "col" | "row";

/** A grabbed boundary: the column or row it sizes, where it starts and its current size (view pixels). */
export interface Boundary {
  axis: ResizeAxis;
  index: number;
  /** View pixel where `index` starts (its left or top edge). */
  start: number;
  /** Its size now, pixels (0 when hidden). */
  size: number;
}

/** One axis of the sheet, as resizing uses it (an `Axis` fits). */
export interface ResizeAxisLike {
  readonly count: number;
  readonly defaultSize: number;
  size(i: number): number;
  nextVisible(i: number): number;
  prevVisible(i: number): number;
}

/** The sheet's geometry, as resizing uses it (a `SheetGeometry` fits). */
export interface ResizeGeometry {
  readonly headerW: number;
  readonly headerH: number;
  readonly frozenRows: number;
  readonly frozenCols: number;
  readonly frozenW: number;
  readonly frozenH: number;
  readonly lastRow: number;
  readonly lastCol: number;
  /** Maximum digit width of the Normal font, the unit of column widths. */
  readonly mdw: number;
  readonly rows: ResizeAxisLike;
  readonly cols: ResizeAxisLike;
  colX(col: number, v: ViewState): number;
  rowY(row: number, v: ViewState): number;
  hit(x: number, y: number, v: ViewState): Hit;
  mergeAt(row: number, col: number): CellRect | null;
}

/**
 * The boundary at view point (x, y): the right edge of a column header or the bottom edge of
 * a row header, within `GRIP_PX`. At an edge with hidden columns (rows) after it (drawn as a
 * double line), the first hidden one is grabbed from the divider line rightwards (downwards),
 * as in Excel, so dragging shows it again; only the pixels left of (above) the line still size
 * the visible one. Hidden ones before the first visible column (row) are grabbed at its left
 * (top) edge.
 */
export function boundaryAt(geo: ResizeGeometry, v: ViewState, x: number, y: number): Boundary | null {
  if (x < 0 || y < 0 || x > v.width || y > v.height) return null;
  const inColHeader = y < geo.headerH && x >= geo.headerW - GRIP_PX;
  const inRowHeader = x < geo.headerW && y >= geo.headerH - GRIP_PX;
  if (inColHeader === inRowHeader) return null;
  const axis: ResizeAxis = inColHeader ? "col" : "row";
  const a = axis === "col" ? geo.cols : geo.rows;
  const pos = axis === "col" ? x : y;
  const startOf = (i: number) => (axis === "col" ? geo.colX(i, v) : geo.rowY(i, v));
  const indexAt = (p: number) => {
    const h = axis === "col" ? geo.hit(Math.max(p, geo.headerW), 0, v) : geo.hit(0, Math.max(p, geo.headerH), v);
    return h.area === "colHeader" ? h.col : h.area === "rowHeader" ? h.row : -1;
  };
  // The edge ending the index under the pointer, or the one under the pointer minus the grip
  // (just right of an edge, including the frozen pane's last edge).
  let b = -1;
  let edge = 0;
  for (const i of [indexAt(pos), indexAt(pos - GRIP_PX), indexAt(pos - HIDDEN_GRIP_PX - 1)]) {
    if (i < 0 || a.size(i) <= 0) continue;
    const e = startOf(i) + a.size(i);
    const hiddenAfter = i + 1 < a.count && a.size(i + 1) <= 0;
    if (Math.abs(e - pos) <= GRIP_PX || (hiddenAfter && pos >= e && pos - e <= HIDDEN_GRIP_PX)) {
      b = i;
      edge = e;
      break;
    }
  }
  if (b < 0) {
    // Hidden ones at the start (column A, row 1): grabbed just right of (below) the header edge.
    const first = a.nextVisible(0);
    const paneEdge = axis === "col" ? geo.headerW : geo.headerH;
    const scrolled = axis === "col" ? v.scrollLeft : v.scrollTop;
    if (first > 0 && a.size(0) <= 0 && scrolled === 0 && pos >= paneEdge - 1 && pos <= paneEdge + HIDDEN_GRIP_PX) {
      return { axis, index: first - 1, start: paneEdge, size: 0 };
    }
    return null;
  }
  // A scrolled column (row) whose edge is under the frozen pane is not grabbable.
  const frozen = axis === "col" ? geo.frozenCols : geo.frozenRows;
  const paneStart = axis === "col" ? geo.headerW + geo.frozenW : geo.headerH + geo.frozenH;
  if (b >= frozen && edge < paneStart) return null;
  if (pos >= edge - 1 && b + 1 < a.count && a.size(b + 1) <= 0) return { axis, index: b + 1, start: edge, size: 0 };
  return { axis, index: b, start: edge - a.size(b), size: a.size(b) };
}

/** The new size of a boundary dragged to view pixel `pos`, clamped to Excel's range. */
export function dragSize(b: Boundary, pos: number): number {
  const max = b.axis === "col" ? MAX_COL_PX : MAX_ROW_PX;
  return Math.max(0, Math.min(max, Math.round(pos - b.start)));
}

/** Excel's column width in characters for `px` pixels, as its tooltip and dialog show it. */
export function colChars(px: number, mdw = MDW_PX): number {
  if (px <= 0) return 0;
  // Narrower than one digit plus padding: Excel scales by MDW + 5.
  if (px < mdw + 5) return Math.round((px / (mdw + 5)) * 100) / 100;
  return Math.trunc(((px - 5) / mdw) * 100 + 0.5) / 100;
}

/** The stored `<col width>` that paints `px` pixels (0 hides the column). */
export function storedColWidth(px: number, mdw = MDW_PX): number {
  if (px <= 0) return 0;
  if (px < mdw + 5) return Math.trunc((px / mdw) * 256) / 256;
  return Math.trunc(((colChars(px, mdw) * mdw + 5) / mdw) * 256) / 256;
}

/** A row of `px` pixels in points (0 hides the row). */
export function rowPoints(px: number): number {
  return px <= 0 ? 0 : (Math.round(px) * 72) / 96;
}

/**
 * The columns (rows) a resize of `index` applies to: every selected one when whole columns
 * (rows) are selected and `index` is among them, as in Excel; otherwise `index` alone.
 * Whole columns span every row of the sheet (to `SHEET_ROWS`, a column header selection),
 * whole rows every column (to `SHEET_COLS`); a range that only reaches the used range's end
 * (C1:D202 on data ending at row 202) is cells, and only the dragged column resizes. Hidden
 * rows (columns) at the start still count as whole. `geo.lastRow` / `geo.lastCol` are unused
 * and kept for callers.
 */
export function resizeTargets(
  axis: ResizeAxis,
  index: number,
  sel: CellRect | null,
  geo: Pick<ResizeGeometry, "rows" | "cols" | "lastRow" | "lastCol">,
): number[] {
  if (sel) {
    const spans = (a: ResizeAxisLike, first: number, last: number, end: number) => first <= a.nextVisible(0) && last >= end - 1;
    const whole = axis === "col" ? spans(geo.rows, sel.firstRow, sel.lastRow, SHEET_ROWS) : spans(geo.cols, sel.firstCol, sel.lastCol, SHEET_COLS);
    const [first, last] = axis === "col" ? [sel.firstCol, sel.lastCol] : [sel.firstRow, sel.lastRow];
    if (whole && index >= first && index <= last && last - first < MAX_RESIZE) {
      return Array.from({ length: last - first + 1 }, (_, i) => first + i);
    }
  }
  return [index];
}

/** A cell's text as the grid shows it: its formula in formula view, else its display text. */
export function shownText(ref: CellRef, showFormulas: boolean): string {
  return showFormulas && ref.cell.formula ? `=${ref.cell.formula}` : cellText(ref);
}

/**
 * Pixels column `col` needs to show the widest displayed text of rows `r0`…`r1` on one line
 * (Excel's AutoFit): each line's width with glyph advances snapped to whole pixels, plus
 * padding, gridline and indent (`neededWidth`). Merged cells and rotated text are left out,
 * as Excel does. `null` when the column shows no text (AutoFit then leaves it as it is).
 */
export function autofitColPx(o: {
  col: number;
  r0: number;
  r1: number;
  source: Pick<CellSource, "cellAt">;
  geo: Pick<ResizeGeometry, "mergeAt">;
  showFormulas: boolean;
  /** Width of `text` in a cell of `style`, glyphs snapped to whole pixels (Excel's layout). */
  textWidth: (style: TileStyle, text: string) => number;
}): number | null {
  let best: number | null = null;
  for (let r = o.r0; r <= o.r1; r++) {
    const ref = o.source.cellAt(r, o.col);
    if (!ref) continue;
    const text = shownText(ref, o.showFormulas);
    if (!text || ref.style.rotation) continue;
    const m = o.geo.mergeAt(r, o.col);
    if (m && (m.firstCol !== m.lastCol || m.firstRow !== m.lastRow)) continue;
    let w = 0;
    for (const line of text.split(/\r?\n/)) w = Math.max(w, o.textWidth(ref.style, line));
    const need = neededWidth(Math.ceil(w), (ref.style.indent || 0) * INDENT_PX);
    best = Math.max(best ?? 0, need);
  }
  return best === null ? null : Math.min(MAX_COL_PX, best);
}

/** `runs` with `sizes` (index → size, 0 = hidden) laid over them; ascending, no overlap. */
export function overlayRuns(runs: SheetAxisRun[], sizes: Map<number, number>): SheetAxisRun[] {
  if (!sizes.size) return runs;
  const set: SheetAxisRun[] = [];
  for (const i of [...sizes.keys()].sort((a, b) => a - b)) {
    const size = sizes.get(i)!;
    const last = set[set.length - 1];
    if (last && last.last === i - 1 && last.size === size) last.last = i;
    else set.push({ first: i, last: i, size, hidden: size <= 0 });
  }
  const out: SheetAxisRun[] = [];
  let j = 0;
  for (const r of runs) {
    let cur = r.first;
    while (j < set.length && set[j].last < r.first) j++;
    for (let k = j; k < set.length && set[k].first <= r.last && cur <= r.last; k++) {
      const u = set[k];
      if (u.first > cur) out.push({ ...r, first: cur, last: u.first - 1 });
      cur = Math.max(cur, u.last + 1);
    }
    if (cur <= r.last) out.push({ ...r, first: cur, last: r.last });
  }
  return [...out, ...set].sort((a, b) => a.first - b.first);
}

/** The layout with new column widths (stored characters) and row heights (points) applied. */
export function withSizes<L extends { cols: SheetAxisRun[]; rows: SheetAxisRun[] }>(l: L, cols: Map<number, number>, rows: Map<number, number>): L {
  return { ...l, cols: overlayRuns(l.cols, cols), rows: overlayRuns(l.rows, rows) };
}
