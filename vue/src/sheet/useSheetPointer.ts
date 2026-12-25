/**
 * The canvas grid's pointer: a click selects a cell (over the headers: whole rows or columns, to
 * the sheet's end, the corner: the whole sheet, the active cell kept), a drag extends the range
 * and keeps scrolling past the viewport edge while the button is held, a double click opens the
 * cell editor. ⌘-click (Ctrl-click off the Mac) adds a range, or takes a selected cell out; a
 * ⌘-drag then grows the added range. Text selection never starts in the grid. Positions are view
 * pixels (zoom 100 %), see `zoomMath.clientToView`.
 */
import { onMounted, onUnmounted, type Ref, type ShallowRef } from "vue";
import type { SheetGeometry, ViewState } from "amba-office-render";
import type { useSheetSelection } from "./useSheetSelection";
import { clientToView } from "amba-office-render";
import { AUTOSCROLL_TICK_MS, autoScrollStep, scrollEdges, SHEET_COLS, SHEET_ROWS } from "amba-office-render";

/** A header selects to the sheet's end (Excel): render-ts `wholeOf` reads only that as whole rows or columns. */
const LAST_ROW = SHEET_ROWS - 1;
const LAST_COL = SHEET_COLS - 1;

type Drag = { kind: "cell" } | { kind: "rows"; anchor: number } | { kind: "cols"; anchor: number };

export function useSheetPointer(o: {
  scroller: Ref<HTMLElement | null>;
  geometry: ShallowRef<SheetGeometry | null>;
  view: Ref<ViewState>;
  zoom: Ref<number>;
  sel: ReturnType<typeof useSheetSelection>;
  /** On a Mac ⌘ adds a range, elsewhere Ctrl. */
  mac: boolean;
  scrollTo: (left: number, top: number) => void;
  /** Runs first on a left press: closes popovers and releases the editor's scroll hold. */
  beforeDown: () => void;
  /** The context menu / copy hold of the host ports while a drag is on. */
  hold: (on: boolean) => void;
  openEditor: () => void;
  /** A ⌘-click there follows the cell's link instead of adding a range. */
  hasLink?: (row: number, col: number) => boolean;
  /**
   * A press on a linked picture or shape: plain follows its link, ⌘ (`select`) selects it; true when
   * taken. Over a cell with a link of its own ⌘ follows a link too: that of the object, which is on top.
   */
  drawingLink?: (x: number, y: number, select: boolean) => boolean;
  /** A plain press on a picture, shape or chart selects it instead of the cell. */
  pickDrawing?: (x: number, y: number) => boolean;
  /** A drag that began on a drawing moves or resizes it. */
  dragDrawing?: { move: (e: PointerEvent, at: { x: number; y: number }) => void; drop: () => void };
}) {
  const { sel, geometry, view } = o;
  let drag: Drag | null = null;
  let drawingDrag = false;
  /** The last press was on a linked object: the click it ends in is not the cell's. */
  let linkPressed = false;
  /** The drag keeps the earlier ranges (it started with ⌘ or ⇧ on a multi-range selection). */
  let keep = false;
  let lastPointer: { x: number; y: number } | null = null;
  let autoScroll: ReturnType<typeof setInterval> | null = null;

  function pointAt(e: { clientX: number; clientY: number }) {
    const el = o.scroller.value!;
    const rect = el.getBoundingClientRect();
    return clientToView({ x: e.clientX, y: e.clientY }, { x: rect.left + el.clientLeft, y: rect.top + el.clientTop }, o.zoom.value);
  }

  function onPointerDown(e: PointerEvent) {
    const geo = geometry.value;
    if (!geo || e.button !== 0) return;
    o.beforeDown();
    const { x, y } = pointAt(e);
    if (x > view.value.width || y > view.value.height) return; // scrollbars
    e.preventDefault();
    o.scroller.value?.focus({ preventScroll: true });
    o.hold(true);
    const hit = geo.hit(x, y, view.value);
    linkPressed = false;
    const lastRow = LAST_ROW;
    const lastCol = LAST_COL;
    const add = (o.mac ? e.metaKey : e.ctrlKey) && !e.shiftKey;
    // Shift extends the last range; the earlier ranges stay while ⇧ or ⌘ is held.
    keep = add || (e.shiftKey && sel.ranges.value.length > 1);
    if (hit.area === "cell" && !e.shiftKey && o.drawingLink) {
      const followed = add && !!o.hasLink?.(hit.row, hit.col) && o.drawingLink(x, y, false);
      if (followed || o.drawingLink(x, y, add)) {
        linkPressed = true;
        drawingDrag = !followed && add && !!o.dragDrawing;
        return o.hold(false);
      }
    }
    if (hit.area === "cell" && !add && !e.shiftKey && o.pickDrawing?.(x, y)) {
      drawingDrag = !!o.dragDrawing;
      return o.hold(false);
    }
    if (hit.area === "cell") {
      if (add && o.hasLink?.(hit.row, hit.col)) return o.hold(false);
      if (add) sel.toggleCell(hit.row, hit.col);
      else sel.select(hit.row, hit.col, e.shiftKey, false);
      drag = { kind: "cell" };
    } else if (hit.area === "rowHeader") {
      const anchor = e.shiftKey ? sel.anchor.value.row : hit.row;
      const r = { firstRow: anchor, lastRow: hit.row, firstCol: 0, lastCol };
      if (add) sel.addRect(r);
      else sel.selectRect(r, keep);
      drag = { kind: "rows", anchor };
    } else if (hit.area === "colHeader") {
      const anchor = e.shiftKey ? sel.anchor.value.col : hit.col;
      const r = { firstRow: 0, lastRow, firstCol: anchor, lastCol: hit.col };
      if (add) sel.addRect(r);
      else sel.selectRect(r, keep);
      drag = { kind: "cols", anchor };
    } else {
      sel.selectSheet();
    }
    lastPointer = { x, y };
  }

  /** Text selection never starts in the grid (the editor stops its own mousedown). */
  function onMouseDown(e: MouseEvent) {
    e.preventDefault();
  }

  function onDoubleClick(e: MouseEvent) {
    const geo = geometry.value;
    if (!geo) return;
    const { x, y } = pointAt(e);
    const hit = geo.hit(x, y, view.value);
    if (hit.area !== "cell") return;
    sel.select(hit.row, hit.col, false, false);
    o.openEditor();
  }

  /** Extends the dragged selection to (x, y), scrolling when it is past an edge. */
  function dragTo(x: number, y: number) {
    const geo = geometry.value;
    if (!drag || !geo) return;
    const v = view.value;
    // Excel's speed: faster the further past the edge (render-ts autoScrollStep).
    const step = autoScrollStep(x, y, scrollEdges(geo, v));
    const dx = drag.kind === "rows" ? 0 : step.dx;
    const dy = drag.kind === "cols" ? 0 : step.dy;
    if ((dx && v.scrollLeft + dx >= 0) || (dy && v.scrollTop + dy >= 0)) o.scrollTo(Math.max(0, v.scrollLeft + dx), Math.max(0, v.scrollTop + dy));
    const cx = Math.max(geo.headerW, Math.min(x, v.width - 1));
    const cy = Math.max(geo.headerH, Math.min(y, v.height - 1));
    const lastRow = LAST_ROW;
    const lastCol = LAST_COL;
    if (drag.kind === "rows") {
      const h = geo.hit(0, cy, view.value);
      if (h.area === "rowHeader") sel.selectRect({ firstRow: drag.anchor, lastRow: h.row, firstCol: 0, lastCol }, keep);
    } else if (drag.kind === "cols") {
      const h = geo.hit(cx, 0, view.value);
      if (h.area === "colHeader") sel.selectRect({ firstRow: 0, lastRow, firstCol: drag.anchor, lastCol: h.col }, keep);
    } else {
      const h = geo.hit(cx, cy, view.value);
      if (h.area === "cell") sel.select(h.row, h.col, true, false);
    }
    const outside = !!(step.dx || step.dy);
    if (outside && !autoScroll) {
      autoScroll = setInterval(() => lastPointer && dragTo(lastPointer.x, lastPointer.y), AUTOSCROLL_TICK_MS);
    } else if (!outside) stopAutoScroll();
  }

  function stopAutoScroll() {
    if (autoScroll) clearInterval(autoScroll);
    autoScroll = null;
  }

  function onPointerMove(e: PointerEvent) {
    if (drawingDrag) return o.dragDrawing?.move(e, pointAt(e));
    if (!drag) return;
    lastPointer = pointAt(e);
    dragTo(lastPointer.x, lastPointer.y);
  }

  function onPointerUp() {
    if (drawingDrag) o.dragDrawing?.drop();
    drawingDrag = false;
    if (drag) o.hold(false);
    drag = null;
    lastPointer = null;
    stopAutoScroll();
  }

  onMounted(() => {
    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", onPointerUp);
  });
  onUnmounted(() => {
    window.removeEventListener("pointermove", onPointerMove);
    window.removeEventListener("pointerup", onPointerUp);
    stopAutoScroll();
  });

  /** Whether a click belongs to a linked object that took its press; asked once, by that click. */
  function linkTookClick(): boolean {
    const took = linkPressed;
    linkPressed = false;
    return took;
  }

  return { pointAt, linkTookClick, onPointerDown, onMouseDown, onDoubleClick, dragging: () => drag !== null };
}
