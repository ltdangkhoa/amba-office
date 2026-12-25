/*
 * A host may keep its own copy of this module; keep both in step.
 */
/**
 * Charts, pictures and shapes over the canvas grid: the crate draws each drawing anchored on
 * the sheet into an AMBD display list (`sheet_drawings_json`); the grid paints them above the
 * cells, region by region (frozen panes included), so they scroll with the sheet like the
 * cells under them.
 */
import { cssFont, decodeDisplayList, type DisplayList, type FontRecord } from "../ambd.js";
import { loadDisplayListImages, paintDisplayList, type PaintOptions } from "../paint.js";
import type { ChartLegendPosition, ChartTypeName } from "../edit/editTransport.js";
import type { Region, SheetGeometry } from "./geometry.js";
import type { Ctx2D } from "./paintCells.js";

/** A cell corner plus an offset into the cell, CSS px (the crate's `CellPoint`). */
export interface SheetCellPoint {
  row: number;
  col: number;
  dx: number;
  dy: number;
}

/** One series of a chart (the crate's `ChartSeriesSummary`): ranges as the chart part writes them (`'Sheet 1'!$B$2:$B$5`), what `setSeriesRange` takes. */
export interface SheetChartSeriesSummary {
  /** The name as shown (a reference's cached text); null without one. */
  name: string | null;
  /** The cell the name reads; send it as `name` to keep the link, else send `name`. */
  nameRef: string | null;
  /** Categories (a scatter's X values); null for typed-in data. */
  categories: string | null;
  /** Values (a scatter's Y values); null for typed-in data. */
  values: string | null;
}

/**
 * What a chart is set to (the crate's `ChartSummary`), each field in the form the chart edit
 * that sets it takes, so a prompt can be prefilled and a menu can tick the current choice.
 */
export interface SheetChartSummary {
  /** The title shown (an automatic title included); null without one. */
  title: string | null;
  /** A `CHART_TYPE_NAMES` entry; `other` for a combo, 3-D, bubble, stock, surface or radar chart; null without a plot. */
  type: ChartTypeName | "other" | null;
  /** Null when the chart has no legend. */
  legend: ChartLegendPosition | null;
  /** Titles of the category and value axes (the `axis` names `setAxisTitle` takes); null without one. */
  axisTitles: { category: string | null; value: string | null };
  /** In plot order: index `i` is the `series` `setSeriesRange` takes. */
  series: SheetChartSeriesSummary[];
}

/** Where an internal drawing link points (the crate's `LinkPlace`): a tab name and an A1 cell or range without `$`. */
export interface SheetLinkPlace {
  sheet: string;
  cell: string;
}

/**
 * The link of a drawing (the crate's `DrawingLink`, from the object's `a:hlinkClick`): `url`
 * for an external target (open it after the host's usual confirmation), or `location` for a
 * place in the workbook (`'TOTAL SUMMARY'!A1`, a defined name), with `place` when the
 * location is a cell or range reference. The sheet is not checked: a hidden or missing one is
 * the host's call.
 */
export interface SheetDrawingLink {
  url?: string;
  /** The target after its `#`, as written. */
  location?: string;
  place?: SheetLinkPlace;
  tooltip?: string;
}

/** One drawing as `sheet_drawings_json` writes it. */
export interface SheetDrawingJson {
  id: number;
  name: string;
  kind: "chart" | "picture" | "shape";
  from: SheetCellPoint;
  /** Bottom-right corner of a two-cell anchor. */
  to?: SheetCellPoint | null;
  /** Size in CSS px at zoom 1. */
  width: number;
  height: number;
  /** False for a stand-in box of something the crate does not draw. */
  native: boolean;
  /** Index of the anchor in the sheet's drawing part (the crate's `SheetChart::anchor`; what a move or delete names). */
  anchor?: number;
  /** AMBD bytes: base64 (the JSON) or the bytes themselves. */
  ambd: string | ArrayBuffer | Uint8Array;
  /** A chart's settings (absent on pictures and shapes, and from crates before it). */
  chart?: SheetChartSummary;
  /** The object's link; absent without one (and from crates before it). */
  link?: SheetDrawingLink;
}

/** A font the drawings use (the crate's `FontUse`): register it before or after painting. */
export interface SheetDrawingFont {
  family: string;
  weight: number;
  italic: boolean;
  syntheticBold?: boolean;
  syntheticItalic?: boolean;
  /**
   * The face's index in the document's font library (crate 0.9.0 on). The entry as a whole is
   * the crate's `FontUse` serialised: send it back as is and the host deserialises it for
   * `font_data`, with no second `sheet_drawings` call.
   */
  face?: number;
}

/** What `sheet_drawings_json` returns (parsed). */
export interface SheetDrawingsJson {
  sheetIndex?: number;
  drawings: SheetDrawingJson[];
  fonts?: SheetDrawingFont[];
}

/** A drawing ready to paint: its anchor, size in CSS px and decoded drawing (points). */
export interface GridChart {
  id: number;
  name: string;
  /** `chart`, `picture` or `shape` (text box, line, group…). */
  kind: SheetDrawingJson["kind"];
  from: SheetCellPoint;
  /** Bottom-right corner of a two-cell anchor, when the crate sent it. */
  to?: SheetCellPoint | null;
  width: number;
  height: number;
  native: boolean;
  /** Index of the anchor in the sheet's drawing part; -1 when the answer did not carry it (then it cannot be moved or deleted). */
  anchor: number;
  list: DisplayList;
  /** A chart's settings, when the crate sent them. */
  chart?: SheetChartSummary;
  /** The object's link, when it has one: a click follows it (`drawinglink`). */
  link?: SheetDrawingLink;
}

function bytesOf(b: SheetDrawingJson["ambd"]): Uint8Array {
  if (b instanceof Uint8Array) return b;
  if (b instanceof ArrayBuffer) return new Uint8Array(b);
  const bin = atob(b);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/** Decodes the drawings; one whose list does not decode is left out (and reported). */
export function decodeCharts(drawings: SheetDrawingJson[], onError?: (d: SheetDrawingJson, e: unknown) => void): GridChart[] {
  const out: GridChart[] = [];
  for (const c of drawings) {
    try {
      const list = decodeDisplayList(bytesOf(c.ambd));
      const chart: GridChart = { id: c.id, name: c.name, kind: c.kind ?? "chart", from: c.from, to: c.to ?? null, width: c.width, height: c.height, native: c.native, anchor: typeof c.anchor === "number" ? c.anchor : -1, list };
      if (c.chart) chart.chart = c.chart;
      if (c.link && (typeof c.link.url === "string" || typeof c.link.location === "string")) chart.link = c.link;
      out.push(chart);
    } catch (e) {
      onError?.(c, e);
    }
  }
  return out;
}

/**
 * Decodes the pictures of `charts` off the UI thread (`createImageBitmap`), once per list;
 * `ready` repaints when they have arrived. Decoded images live as long as their list.
 */
export function loadChartImages(charts: GridChart[], ready: () => void): void {
  // A WebView without createImageBitmap (or a list that fails) leaves its pictures out.
  const load = (c: GridChart) => {
    try {
      return loadDisplayListImages(c.list).catch(() => {});
    } catch {
      return Promise.resolve();
    }
  };
  const lists = charts.filter((c) => c.list.images.length).map(load);
  if (lists.length) void Promise.all(lists).then(ready);
}

export function resolveChartFont(font: FontRecord, size: number): string {
  return `${cssFont(font, size)}, "Noto Sans", sans-serif`;
}

/** The chart's top-left corner in view pixels inside `reg`. */
export function chartOrigin(geo: SheetGeometry, reg: Region, c: GridChart): { x: number; y: number } {
  return {
    x: geo.headerW + geo.cols.offset(c.from.col) + c.from.dx - reg.sx,
    y: geo.headerH + geo.rows.offset(c.from.row) + c.from.dy - reg.sy,
  };
}

const HANDLE = 6;

/**
 * The outline and eight handles of the selected drawing `c`, in every region it crosses: what
 * `paintFrame` draws for `FrameInput.drawing`, under the frozen-pane lines and the headers.
 * For a drag's ghost and a style of its own, see `paintDrawingSelection`.
 */
export function paintSelectedDrawing(c2: Ctx2D, geo: SheetGeometry, regions: Region[], c: GridChart, color: string): void {
  const ctx = c2 as CanvasRenderingContext2D;
  for (const reg of regions) {
    const o = chartOrigin(geo, reg, c);
    if (o.x >= reg.x + reg.w || o.y >= reg.y + reg.h || o.x + c.width <= reg.x || o.y + c.height <= reg.y) continue;
    ctx.save();
    ctx.beginPath();
    ctx.rect(reg.x, reg.y, reg.w, reg.h);
    ctx.clip();
    ctx.strokeStyle = color;
    ctx.lineWidth = 1;
    ctx.strokeRect(o.x + 0.5, o.y + 0.5, c.width - 1, c.height - 1);
    ctx.fillStyle = "#fff";
    for (const fx of [0, 0.5, 1]) {
      for (const fy of [0, 0.5, 1]) {
        if (fx === 0.5 && fy === 0.5) continue;
        const hx = o.x + fx * c.width - HANDLE / 2;
        const hy = o.y + fy * c.height - HANDLE / 2;
        ctx.fillRect(hx, hy, HANDLE, HANDLE);
        ctx.strokeRect(hx + 0.5, hy + 0.5, HANDLE - 1, HANDLE - 1);
      }
    }
    ctx.restore();
  }
}

export type ListPainter = (ctx: CanvasRenderingContext2D, list: DisplayList, opts: PaintOptions) => unknown;

/** Paints `charts` into every region they cross, clipped to it; returns how many were drawn. */
export function paintCharts(ctx: Ctx2D, geo: SheetGeometry, regions: Region[], charts: GridChart[], dpr: number, paint: ListPainter = paintDisplayList): number {
  let drawn = 0;
  for (const reg of regions) {
    for (const c of charts) {
      const o = chartOrigin(geo, reg, c);
      if (o.x >= reg.x + reg.w || o.y >= reg.y + reg.h || o.x + c.width <= reg.x || o.y + c.height <= reg.y) continue;
      ctx.save();
      ctx.beginPath();
      ctx.rect(reg.x, reg.y, reg.w, reg.h);
      ctx.clip();
      const scale = c.list.width > 0 ? c.width / c.list.width : 1;
      paint(ctx as CanvasRenderingContext2D, c.list, { scale, dpr, origin: o, resolveFont: resolveChartFont });
      ctx.restore();
      drawn++;
    }
  }
  return drawn;
}
