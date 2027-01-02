/*
 * A host may keep its own copy of this module; keep both in step.
 */
/**
 * Paints the cells of one region of the canvas grid: paper, loading
 * placeholders, gridlines, fills, merges, text and borders, in that order. All coordinates
 * are CSS pixels (the caller scales the context by `devicePixelRatio`).
 */
import { paintBorders } from "./borders.js";
import { hasValue, type CellSource } from "./cellSource.js";
import { fillCell, paintGraphic } from "./cellDecor.js";
import type { Region, SheetGeometry } from "./geometry.js";
import { paintText } from "./paintText.js";
import { OVERFLOW_LIMIT, type MeasureCache } from "./textLayout.js";

export { autofitRef, autofitTextWidth, cellText, hAlignOf } from "./paintText.js";
export { edgeWidth } from "./borders.js";

/** The part of `CanvasRenderingContext2D` the grid uses (tests record it). */
export type Ctx2D = Pick<
  CanvasRenderingContext2D,
  | "save" | "restore" | "beginPath" | "rect" | "clip" | "fillRect" | "fillText" | "moveTo" | "lineTo" | "stroke"
  | "setLineDash" | "translate" | "rotate" | "setTransform" | "clearRect" | "measureText"
  | "font" | "fillStyle" | "strokeStyle" | "lineWidth" | "textAlign" | "textBaseline"
> &
  Partial<Pick<CanvasRenderingContext2D, "direction">>;

export interface Palette {
  paper: string;
  grid: string;
  placeholder: string;
  text: string;
  headerBg: string;
  headerText: string;
  headerLine: string;
  headerActiveBg: string;
  headerActiveText: string;
  frozenLine: string;
  /** The selected range: translucent fill and outline. */
  selectionFill: string;
  selectionLine: string;
  /** Find matches: soft fill and outline; the current match stronger. */
  findFill: string;
  findLine: string;
  findCurrentFill: string;
  findCurrentLine: string;
}

export const LIGHT_PALETTE: Palette = {
  paper: "#FFFFFF",
  grid: "#D4D4D4",
  placeholder: "#F3F4F6",
  text: "#000000",
  headerBg: "#F3F4F6",
  headerText: "#4B5563",
  headerLine: "#D1D5DB",
  headerActiveBg: "#DBE7FB",
  headerActiveText: "#1D4ED8",
  frozenLine: "#6B7280",
  selectionFill: "rgba(26, 115, 232, 0.12)",
  selectionLine: "#1A73E8",
  // Find yellow, as spreadsheet apps and Chrome mark matches: painted over the text, so
  // the fills are translucent (on white ≈ #FFF0B2 and #FFE066). The paper stays white in the
  // dark theme, so one set reads in both.
  findFill: "rgba(255, 204, 0, 0.30)",
  findLine: "rgba(217, 119, 6, 0.55)",
  findCurrentFill: "rgba(255, 204, 0, 0.60)",
  findCurrentLine: "#D97706",
};

/** Headers in the dark theme; the paper stays white, as in Excel. */
export const DARK_HEADERS: Partial<Palette> = {
  headerBg: "#2A2E35",
  headerText: "#C3C8D0",
  headerLine: "#41464F",
  headerActiveBg: "#1E3A5F",
  headerActiveText: "#9CC3FF",
};

export interface PaintOptions {
  geo: SheetGeometry;
  source: CellSource;
  measure: MeasureCache;
  palette: Palette;
  /** Formula view: cells with a formula show it instead of their value. */
  showFormulas?: boolean;
  /** Mark the cells whose value the crate computed. */
  computedMarks?: boolean;
  /** Mark the numbers that are stored as text. */
  numberTextMarks?: boolean;
  /** The cell being typed in: its text is not painted. */
  editing?: { row: number; col: number } | null;
  /** The context's current font (set only when it changes; reset by `save`/`restore`). */
  state: { font: string };
  /** Device pixels to a pixel of the sheet. Default: 1. */
  scale?: number;
}

export interface PaintStats {
  cells: number;
  texts: number;
  placeholders: number;
  /** Drawings painted (one per region each crosses). */
  charts?: number;
}

export function paintRegion(ctx: Ctx2D, reg: Region, o: PaintOptions, stats: PaintStats) {
  const { geo, source, palette } = o;
  const X = (c: number) => geo.headerW + geo.cols.offset(c) - reg.sx;
  const Y = (r: number) => geo.headerH + geo.rows.offset(r) - reg.sy;

  ctx.save();
  ctx.beginPath();
  ctx.rect(reg.x, reg.y, reg.w, reg.h);
  ctx.clip();
  // Not the page's: a cell that reads from right to left sets its own (`paintText`).
  ctx.direction = "ltr";
  ctx.fillStyle = palette.paper;
  ctx.fillRect(reg.x, reg.y, reg.w, reg.h);

  // Rows shown (hidden ones have no height).
  const rows: number[] = [];
  for (let r = reg.r0; r <= reg.r1; r++) if (geo.rows.size(r) > 0) rows.push(r);
  const cols: number[] = [];
  for (let c = reg.c0; c <= reg.c1; c++) if (geo.cols.size(c) > 0) cols.push(c);

  // Loading placeholders: whole cells whose tile is not there yet.
  // One area for the rows that miss the same columns: zoomed out there are millions of cells.
  ctx.fillStyle = palette.placeholder;
  let missing: number[] = [];
  let from = 0;
  const fillMissing = (to: number) => {
    for (let i = 0; i < missing.length; i += 2) ctx.fillRect(X(missing[i]), from, X(missing[i + 1] + 1) - X(missing[i]), to - from);
  };
  for (const r of rows) {
    /** First and last column of each stretch. */
    const now: number[] = [];
    let open = false;
    for (const c of cols) {
      const gone = !source.loaded(r, c);
      if (gone) {
        stats.placeholders++;
        if (open) now[now.length - 1] = c;
        else now.push(c, c);
      }
      open = gone;
    }
    if (now.length === missing.length && now.every((c, i) => c === missing[i])) continue;
    fillMissing(Y(r));
    missing = now;
    from = Y(r);
  }
  if (rows.length > 0) fillMissing(Y(rows[rows.length - 1] + 1));

  // Gridlines on the right and bottom pixel of each cell.
  if (geo.showGridLines) {
    ctx.fillStyle = palette.grid;
    for (const c of cols) ctx.fillRect(X(c + 1) - 1, reg.y, 1, reg.h);
    for (const r of rows) ctx.fillRect(reg.x, Y(r + 1) - 1, reg.w, 1);
  }

  const merges = geo.mergesIn(reg.r0, reg.r1, reg.c0, reg.c1);
  const inMerge = (r: number, c: number) => geo.mergeAt(r, c) !== null;

  // Fills (a filled cell hides its gridlines, as in Excel).
  for (const r of rows) {
    source.forRow(r, reg.c0, reg.c1, (ref) => {
      stats.cells++;
      const fill = ref.style.fill;
      if (fill === null || geo.mergeAt(r, ref.cell.col)) return;
      fillCell(ctx, fill, ref.style.pattern, X(ref.cell.col) - 1, Y(r) - 1, geo.cols.size(ref.cell.col) + 1, geo.rows.size(r) + 1);
    });
  }
  // Merges: one area with the top-left cell's fill, no inner gridlines.
  for (const m of merges) {
    const ref = source.cellAt(m.firstRow, m.firstCol);
    const loaded = source.loaded(m.firstRow, m.firstCol);
    const x0 = X(m.firstCol);
    const y0 = Y(m.firstRow);
    const fill = loaded && ref?.style.fill != null;
    const box = [x0 - (fill ? 1 : 0), y0 - (fill ? 1 : 0), X(m.lastCol + 1) - x0 - (fill ? 0 : 1), Y(m.lastRow + 1) - y0 - (fill ? 0 : 1)] as const;
    if (fill) fillCell(ctx, ref!.style.fill!, ref!.style.pattern, ...box);
    else {
      ctx.fillStyle = !loaded ? palette.placeholder : palette.paper;
      ctx.fillRect(...box);
    }
  }
  // Data bars and icons of conditional formats, under the text.
  for (const r of rows) {
    source.forRow(r, reg.c0, reg.c1, (ref) => {
      const g = ref.cell.graphic;
      if (!g) return;
      const m = geo.mergeAt(r, ref.cell.col);
      const x0 = X(m ? m.firstCol : ref.cell.col);
      const y0 = Y(m ? m.firstRow : r);
      const w = (m ? X(m.lastCol + 1) : X(ref.cell.col + 1)) - x0;
      const h = (m ? Y(m.lastRow + 1) : Y(r + 1)) - y0;
      if (ref.cell.bar) paintGraphic(ctx, ref.cell.bar, x0, y0, w, h);
      paintGraphic(ctx, g, x0, y0, w, h);
    });
  }

  // Text. Cells left and right of the region are scanned too: their text may overflow in.
  const { editing } = o;
  const typedIn = (r: number, c: number) => !!editing && editing.row === r && editing.col === c;
  const scan0 = Math.max(0, reg.c0 - OVERFLOW_LIMIT);
  const scan1 = Math.min(geo.cols.count - 1, reg.c1 + OVERFLOW_LIMIT);
  for (const r of rows) {
    source.forRow(r, scan0, scan1, (ref) => {
      if (!hasValue(ref) || inMerge(r, ref.cell.col) || typedIn(r, ref.cell.col)) return;
      paintText(ctx, ref, { row: r, col: ref.cell.col, lastRow: r, lastCol: ref.cell.col }, X, Y, o, inMerge, reg, stats);
    });
  }
  for (const m of merges) {
    const ref = source.cellAt(m.firstRow, m.firstCol);
    if (hasValue(ref) && !typedIn(m.firstRow, m.firstCol)) paintText(ctx, ref!, { row: m.firstRow, col: m.firstCol, lastRow: m.lastRow, lastCol: m.lastCol }, X, Y, o, inMerge, reg, stats);
  }

  // Borders, skipping the edges inside a merge.
  for (const r of rows) {
    source.forRow(r, reg.c0, reg.c1, (ref) => paintBorders(ctx, ref, r, ref.cell.col, X, Y, geo.mergeAt(r, ref.cell.col), palette));
  }
  for (const m of merges) {
    // The edge of the row above or below the region reaches a pixel into it.
    for (const r of [reg.r0 - 1, reg.r1 + 1]) {
      if (r < m.firstRow || r > m.lastRow) continue;
      source.forRow(r, Math.max(m.firstCol, reg.c0), Math.min(m.lastCol, reg.c1), (ref) => paintBorders(ctx, ref, r, ref.cell.col, X, Y, m, palette));
    }
  }

  ctx.restore();
  o.state.font = "";
}

