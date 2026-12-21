/**
 * The geometry of selecting, moving and resizing a picture, shape or chart on a spreadsheet
 * grid: the topmost object under the pointer, which handle is under it, the box a drag gives
 * (⇧ keeps the aspect ratio, ⌥ snaps to cell edges as Excel does) and the anchor corners of
 * that box. Pure code.
 *
 * The parameters are structural: any geometry with the two axes, the header sizes and the
 * paint regions fits (this package's `SheetGeometry` or a host's own), and any drawing with an
 * anchor corner and a size (this package's `GridChart` plus the host's anchor index, or a
 * host's own).
 */
import type { Axis } from "../grid/axis.js";
import type { Region, ViewState } from "../grid/geometry.js";
import type { SheetCellPoint, SheetDrawingLink } from "../grid/sheetDrawings.js";
import type { DrawingPlacement } from "./editTransport.js";

/** The parts of an axis the drawing geometry reads. */
export type DrawingAxis = Pick<Axis, "offset" | "indexAt" | "size">;

/** The parts of a paint region the drawing geometry reads (clip box and scroll offsets). */
export type DrawingRegion = Pick<Region, "x" | "y" | "w" | "h" | "sx" | "sy">;

/** The parts of a sheet geometry the drawing geometry reads (a `SheetGeometry` fits). */
export interface DrawingGeometry {
  readonly rows: DrawingAxis;
  readonly cols: DrawingAxis;
  readonly headerW: number;
  readonly headerH: number;
  regions(view: ViewState): DrawingRegion[];
}

/** A drawing as the edits read it: its top-left anchor corner and its size in CSS px. */
export interface DrawingBox {
  from: SheetCellPoint;
  width: number;
  height: number;
}

/** A drawing that can be edited: its index in the sheet's drawing part (negative: none), its name and kind. */
export interface DrawingObject extends DrawingBox {
  /** Index of the anchor in the sheet's drawing part; a negative one cannot be moved or deleted. */
  anchor: number;
  name: string;
  /** `chart`, `picture` or `shape`. */
  kind?: string;
  /** The object's link (`sheet_drawings_json`'s `link`): a plain click follows it instead of selecting. */
  link?: SheetDrawingLink | null;
}

/** A box in sheet pixels from A1's top-left corner. */
export interface SheetBox {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** A resize handle: which edges it moves (0 left/top, 1 right/bottom, 0.5 neither). */
export interface Handle {
  fx: 0 | 0.5 | 1;
  fy: 0 | 0.5 | 1;
}

/** How far from a handle's centre a press still grabs it (view px). */
export const DRAWING_GRAB_PX = 5;
/** The smallest width or height a resize leaves (px). */
export const DRAWING_MIN_PX = 8;
const FRACTIONS = [0, 0.5, 1] as const;

/** The drawing's top-left corner in view pixels inside `reg`. */
export function drawingOrigin(geo: DrawingGeometry, reg: DrawingRegion, c: DrawingBox): { x: number; y: number } {
  return {
    x: geo.headerW + geo.cols.offset(c.from.col) + c.from.dx - reg.sx,
    y: geo.headerH + geo.rows.offset(c.from.row) + c.from.dy - reg.sy,
  };
}

const inRegion = (reg: DrawingRegion, x: number, y: number) => !(x < reg.x || y < reg.y || x >= reg.x + reg.w || y >= reg.y + reg.h);

/** The topmost drawing under view point (x, y), frozen regions first; null when none. */
export function drawingAt<C extends DrawingBox>(geo: DrawingGeometry, view: ViewState, charts: readonly C[], x: number, y: number): C | null {
  for (const reg of [...geo.regions(view)].reverse()) {
    if (!inRegion(reg, x, y)) continue;
    for (const c of [...charts].reverse()) {
      const o = drawingOrigin(geo, reg, c);
      if (x >= o.x && y >= o.y && x <= o.x + c.width && y <= o.y + c.height) return c;
    }
    return null;
  }
  return null;
}

/**
 * The link under view point (x, y): the topmost drawing there (as `drawingAt`) when it has a
 * link, with that link; null over a drawing without one (even above a linked one) or none.
 */
export function drawingLinkAt<C extends DrawingBox & { link?: SheetDrawingLink | null }>(
  geo: DrawingGeometry,
  view: ViewState,
  charts: readonly C[],
  x: number,
  y: number,
): { drawing: C; link: SheetDrawingLink } | null {
  const c = drawingAt(geo, view, charts, x, y);
  return c?.link ? { drawing: c, link: c.link } : null;
}

/** The drawing's box in sheet pixels at the current column widths and row heights. */
export function sheetBox(geo: DrawingGeometry, c: DrawingBox): SheetBox {
  return { left: geo.cols.offset(c.from.col) + c.from.dx, top: geo.rows.offset(c.from.row) + c.from.dy, width: c.width, height: c.height };
}

/** The handle of `c` under view point (x, y), in any region; null when none. */
export function handleAt(geo: DrawingGeometry, view: ViewState, c: DrawingBox, x: number, y: number): Handle | null {
  for (const reg of geo.regions(view)) {
    if (!inRegion(reg, x, y)) continue;
    const o = drawingOrigin(geo, reg, c);
    for (const fx of FRACTIONS) {
      for (const fy of FRACTIONS) {
        if (fx === 0.5 && fy === 0.5) continue;
        if (Math.abs(x - (o.x + fx * c.width)) <= DRAWING_GRAB_PX && Math.abs(y - (o.y + fy * c.height)) <= DRAWING_GRAB_PX) return { fx, fy };
      }
    }
  }
  return null;
}

/** The cell edge nearest `px` along `axis`. */
export function snapToCellEdge(axis: DrawingAxis, px: number): number {
  const i = axis.indexAt(Math.max(0, px));
  const a = axis.offset(i);
  const b = a + axis.size(i);
  return px - a <= b - px ? a : b;
}

/** The modifier keys of a drag: ⇧ keeps the aspect ratio on a corner, ⌥ snaps to cell edges. */
export interface DragKeys {
  shift?: boolean;
  alt?: boolean;
}

/**
 * The box `start` becomes after the pointer moved (dx, dy): the whole box (no handle) or the
 * edges `handle` holds. ⇧ keeps the aspect ratio on a corner, ⌥ snaps the moving edges to cell
 * edges. Never smaller than 8 px, never left of A or above row 1.
 */
export function dragBox(geo: DrawingGeometry, start: SheetBox, handle: Handle | null, dx: number, dy: number, keys: DragKeys = {}): SheetBox {
  if (!handle) {
    let left = Math.max(0, start.left + dx);
    let top = Math.max(0, start.top + dy);
    if (keys.alt) {
      left = snapToCellEdge(geo.cols, left);
      top = snapToCellEdge(geo.rows, top);
    }
    return { left, top, width: start.width, height: start.height };
  }
  let l = start.left;
  let t = start.top;
  let r = start.left + start.width;
  let b = start.top + start.height;
  if (handle.fx === 0) l = Math.max(0, Math.min(l + dx, r - DRAWING_MIN_PX));
  if (handle.fx === 1) r = Math.max(r + dx, l + DRAWING_MIN_PX);
  if (handle.fy === 0) t = Math.max(0, Math.min(t + dy, b - DRAWING_MIN_PX));
  if (handle.fy === 1) b = Math.max(b + dy, t + DRAWING_MIN_PX);
  if (keys.shift && handle.fx !== 0.5 && handle.fy !== 0.5 && start.height > 0) {
    const ratio = start.width / start.height;
    const w = r - l;
    const h = b - t;
    // The larger relative change wins; the other side follows.
    if (w / start.width >= h / start.height) {
      const nh = w / ratio;
      if (handle.fy === 0) t = b - nh;
      else b = t + nh;
    } else {
      const nw = h * ratio;
      if (handle.fx === 0) l = r - nw;
      else r = l + nw;
    }
  }
  if (keys.alt) {
    if (handle.fx === 0) l = snapToCellEdge(geo.cols, l);
    if (handle.fx === 1) r = Math.max(snapToCellEdge(geo.cols, r), l + DRAWING_MIN_PX);
    if (handle.fy === 0) t = snapToCellEdge(geo.rows, t);
    if (handle.fy === 1) b = Math.max(snapToCellEdge(geo.rows, b), t + DRAWING_MIN_PX);
  }
  return { left: l, top: t, width: r - l, height: b - t };
}

/** The cell corner and offset into it of sheet point (x, y). */
export function cellPointAt(geo: DrawingGeometry, x: number, y: number): SheetCellPoint {
  const col = geo.cols.indexAt(Math.max(0, x));
  const row = geo.rows.indexAt(Math.max(0, y));
  return { row, col, dx: Math.max(0, x - geo.cols.offset(col)), dy: Math.max(0, y - geo.rows.offset(row)) };
}

/** The anchor corners and sheet box of `box` (what a move writes). */
export function placementOf(geo: DrawingGeometry, box: SheetBox): DrawingPlacement {
  return {
    from: cellPointAt(geo, box.left, box.top),
    to: cellPointAt(geo, box.left + box.width, box.top + box.height),
    x: box.left,
    y: box.top,
    width: box.width,
    height: box.height,
  };
}

/** `c` drawn at `box` (its outline while a drag is on). */
export function placedAt<C extends DrawingBox>(geo: DrawingGeometry, c: C, box: SheetBox): C {
  return { ...c, from: cellPointAt(geo, box.left, box.top), width: box.width, height: box.height };
}
