/**
 * The visible half of selecting, moving and resizing a picture, shape or chart on a
 * spreadsheet grid: the selection outline with its eight handles (painted in every region the
 * object crosses, frozen panes included), the pointer cursor over an object or a handle, and a
 * small pointer and key controller that turns client events (at any grid zoom) into the calls
 * of `createDrawingEdit`. With these a host paints nothing itself: it calls
 * `paintDrawingSelection` after its own paint and forwards its events.
 */
import type { ViewState } from "../grid/geometry.js";
import type { Ctx2D } from "../grid/paintCells.js";
import type { DrawingEdit, DrawingKey } from "./drawingEdit.js";
import type { SheetDrawingLink } from "../grid/sheetDrawings.js";
import { drawingAt, drawingLinkAt, drawingOrigin, handleAt, type DrawingBox, type DrawingGeometry, type DrawingObject, type DrawingRegion, type Handle } from "./drawingMove.js";

/** The side of a selection handle (view px). */
export const DRAWING_HANDLE_PX = 7;

/** How the selection outline looks. */
export interface DrawingSelectionStyle {
  /** Outline and handle border. */
  line: string;
  /** Handle fill. */
  handleFill: string;
  /** The outline of a drag or nudge in progress (dashed). */
  ghostLine: string;
}

export const DEFAULT_DRAWING_SELECTION_STYLE: DrawingSelectionStyle = { line: "#1a73e8", handleFill: "#ffffff", ghostLine: "#1a73e8" };

/** The eight handles in paint order: corners and edge midpoints. */
export const DRAWING_HANDLES: readonly Handle[] = [
  { fx: 0, fy: 0 },
  { fx: 0.5, fy: 0 },
  { fx: 1, fy: 0 },
  { fx: 1, fy: 0.5 },
  { fx: 1, fy: 1 },
  { fx: 0.5, fy: 1 },
  { fx: 0, fy: 1 },
  { fx: 0, fy: 0.5 },
];

const crosses = (reg: DrawingRegion, o: { x: number; y: number }, c: DrawingBox) =>
  !(o.x >= reg.x + reg.w || o.y >= reg.y + reg.h || o.x + c.width <= reg.x || o.y + c.height <= reg.y);

/** The handle squares of `c` in view px inside `reg` (top-left corner and side). */
export function handleRects(geo: DrawingGeometry, reg: DrawingRegion, c: DrawingBox, side = DRAWING_HANDLE_PX): { x: number; y: number; size: number; handle: Handle }[] {
  const o = drawingOrigin(geo, reg, c);
  return DRAWING_HANDLES.map((handle) => ({ x: o.x + handle.fx * c.width - side / 2, y: o.y + handle.fy * c.height - side / 2, size: side, handle }));
}

/**
 * Paints the selection of `selected` (outline and eight handles) and, when a drag or nudge is
 * on, the dashed outline of `ghost`, clipped to every region it crosses. Returns how many
 * regions were painted.
 */
export function paintDrawingSelection(
  ctx: Ctx2D,
  geo: DrawingGeometry,
  view: ViewState,
  selected: DrawingBox | null,
  ghost: DrawingBox | null = null,
  style: DrawingSelectionStyle = DEFAULT_DRAWING_SELECTION_STYLE,
): number {
  if (!selected) return 0;
  let painted = 0;
  for (const reg of geo.regions(view)) {
    const shown = ghost ?? selected;
    const o = drawingOrigin(geo, reg, shown);
    const g = ghost ? drawingOrigin(geo, reg, selected) : null;
    if (!crosses(reg, o, shown) && !(g && crosses(reg, g, selected))) continue;
    ctx.save();
    ctx.beginPath();
    ctx.rect(reg.x, reg.y, reg.w, reg.h);
    ctx.clip();
    ctx.lineWidth = 1;
    if (ghost) {
      // The object where it was stays outlined; the box the gesture gives is dashed.
      ctx.strokeStyle = style.line;
      strokeBox(ctx, g!.x, g!.y, selected.width, selected.height);
      ctx.setLineDash([4, 3]);
      ctx.strokeStyle = style.ghostLine;
      strokeBox(ctx, o.x, o.y, shown.width, shown.height);
      ctx.setLineDash([]);
    } else {
      ctx.strokeStyle = style.line;
      strokeBox(ctx, o.x, o.y, shown.width, shown.height);
    }
    ctx.fillStyle = style.handleFill;
    ctx.strokeStyle = style.line;
    for (const h of handleRects(geo, reg, shown)) {
      ctx.fillRect(h.x, h.y, h.size, h.size);
      strokeBox(ctx, h.x, h.y, h.size, h.size);
    }
    ctx.restore();
    painted++;
  }
  return painted;
}

function strokeBox(ctx: Ctx2D, x: number, y: number, w: number, h: number) {
  const l = Math.round(x) + 0.5;
  const t = Math.round(y) + 0.5;
  const r = Math.round(x + w) - 0.5;
  const b = Math.round(y + h) - 0.5;
  ctx.beginPath();
  ctx.moveTo(l, t);
  ctx.lineTo(r, t);
  ctx.lineTo(r, b);
  ctx.lineTo(l, b);
  ctx.lineTo(l, t);
  ctx.stroke();
}

/** The CSS cursor a handle shows. */
export function handleCursor(h: Handle): string {
  if (h.fx === 0.5) return "ns-resize";
  if (h.fy === 0.5) return "ew-resize";
  return h.fx === h.fy ? "nwse-resize" : "nesw-resize";
}

/**
 * The CSS cursor at view point (x, y): a resize arrow over a handle of `selected`, `pointer`
 * over a linked object other than `selected` (with `links`, default true: a plain click
 * follows it), `move` over any other object, null elsewhere (the host keeps its own).
 */
export function drawingCursor(
  geo: DrawingGeometry,
  view: ViewState,
  charts: readonly (DrawingBox & { link?: SheetDrawingLink | null })[],
  selected: DrawingBox | null,
  x: number,
  y: number,
  opts: { links?: boolean } = {},
): string | null {
  const h = selected ? handleAt(geo, view, selected, x, y) : null;
  if (h) return handleCursor(h);
  if (opts.links !== false) {
    const l = drawingLinkAt(geo, view, charts, x, y);
    if (l && l.drawing !== selected) return "pointer";
  }
  return drawingAt(geo, view, charts, x, y) ? "move" : null;
}

/**
 * The view point of a client point: `rect` is the grid element's client box and `zoom` the
 * grid's zoom (view px times zoom are screen px); scroll offsets are already in the view.
 */
export function viewPointOf(clientX: number, clientY: number, rect: { left: number; top: number }, zoom = 1): { x: number; y: number } {
  const z = zoom > 0 && Number.isFinite(zoom) ? zoom : 1;
  return { x: (clientX - rect.left) / z, y: (clientY - rect.top) / z };
}

/** The parts of a pointer event the controller reads (a DOM `PointerEvent` fits). */
export interface DrawingPointerEvent {
  clientX: number;
  clientY: number;
  shiftKey: boolean;
  altKey: boolean;
  /** Ctrl or ⌘ held: a press on a linked object selects it instead of following the link. */
  ctrlKey?: boolean;
  metaKey?: boolean;
  button?: number;
}

/** What a click on a linked drawing gives (`onLink`, the viewer's `drawinglink` event). */
export interface DrawingLinkDetail<C> {
  link: SheetDrawingLink;
  drawing: C;
}

export interface DrawingPointerOptions<C extends DrawingObject> {
  edit: DrawingEdit<C>;
  /** The grid element's client box (`getBoundingClientRect`). */
  rect: () => { left: number; top: number };
  /** The grid zoom (default 1). */
  zoom?: () => number;
  /** Something changed that needs a repaint (a selection, a ghost). */
  repaint?: () => void;
  /**
   * A plain press on a linked object (not the selected one) calls this instead of selecting
   * it, as Excel follows a shape's link on click; Ctrl/⌘ + press selects it. The host follows
   * the link (`{ location, place }`: go to the sheet and cell; `{ url }`: open it after its
   * usual confirmation). Without it, links are not followed and objects select as before.
   */
  onLink?: (detail: DrawingLinkDetail<C>) => void;
  /** Whether links are followed now (default true): false turns `onLink` off. */
  followLinks?: () => boolean;
}

/** Pointer and key handlers for drawings; each returns true when it handled the event. */
export interface DrawingPointer {
  /** A press: follows a link (`onLink`), else selects (and may start a drag of) the object under it; false leaves it to the grid. */
  down(e: DrawingPointerEvent): boolean;
  /** A move: drags while pressed; returns the cursor to show at the point (null: the host's). */
  move(e: DrawingPointerEvent, geo: DrawingGeometry | null, view: ViewState, charts: readonly (DrawingBox & { link?: SheetDrawingLink | null })[]): string | null;
  /** Release: a drag writes its place (one undo step). */
  up(): boolean;
  /** Delete/Backspace, arrows, Escape on the selection. */
  key(e: DrawingKey): boolean;
  /** Stops listening to the edit. */
  dispose(): void;
}

/**
 * Turns pointer and key events into `createDrawingEdit` calls: a primary-button press over an
 * object selects it and may drag it (⇧ keeps the aspect ratio, ⌥ snaps to cell edges), a
 * release writes the gesture, keys nudge or delete. `repaint` runs on every selection change.
 */
export function createDrawingPointer<C extends DrawingObject>(o: DrawingPointerOptions<C>): DrawingPointer {
  const at = (e: DrawingPointerEvent) => viewPointOf(e.clientX, e.clientY, o.rect(), o.zoom?.() ?? 1);
  const off = o.repaint ? o.edit.onChange(() => o.repaint!()) : () => {};
  const follows = (e: DrawingPointerEvent) => !!o.onLink && !e.ctrlKey && !e.metaKey && (o.followLinks?.() ?? true);
  return {
    down(e) {
      if (e.button !== undefined && e.button !== 0) return false;
      const p = at(e);
      if (follows(e)) {
        const hit = o.edit.linkAt(p.x, p.y);
        if (hit) {
          o.onLink!(hit);
          return true;
        }
      }
      return o.edit.press(p.x, p.y);
    },
    move(e, geo, view, charts) {
      const p = at(e);
      if (o.edit.dragging()) {
        o.edit.move(p, { shift: e.shiftKey, alt: e.altKey });
        return null;
      }
      return geo ? drawingCursor(geo, view, charts, o.edit.state().selected, p.x, p.y, { links: follows(e) }) : null;
    },
    up() {
      const was = o.edit.dragging();
      o.edit.up();
      return was;
    },
    key: (e) => o.edit.handleKey(e),
    dispose() {
      off();
    },
  };
}
