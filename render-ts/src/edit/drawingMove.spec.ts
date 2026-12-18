// Selecting, moving and resizing drawings on the grid: the topmost one under the pointer
// (frozen panes first, with the scroll), the handle under the pointer, the box a drag gives
// (⇧ aspect, ⌥ snap to cell edges) and the anchor corners of a box.
import { describe, expect, it } from "vitest";
import { fakeWorkbook } from "../grid/canvasTestKit.testkit.js";
import { SheetGeometry } from "../grid/geometry.js";
import { cellPointAt, dragBox, drawingAt, drawingOrigin, handleAt, placedAt, placementOf, sheetBox, snapToCellEdge, type DrawingGeometry, type DrawingObject } from "./drawingMove.js";

function geometry(frozen: { rows: number; cols: number } | null = null): SheetGeometry {
  const l = fakeWorkbook([{ name: "S", cells: [{ row: 0, col: 0, value: "x" }], layout: { frozen: frozen ? { ...frozen, topLeft: null } : null } }]).layout(null);
  return SheetGeometry.fromLayout(l);
}

function obj(anchor: number, row: number, col: number, w = 100, h = 60, kind = "picture"): DrawingObject & { id: number } {
  return { id: anchor + 2, anchor, name: `Object ${anchor}`, kind, from: { row, col, dx: 0, dy: 0 }, width: w, height: h };
}

const view = { width: 800, height: 600, scrollLeft: 0, scrollTop: 0 };

describe("hit-testing drawings", () => {
  it("hits the topmost object under the pointer and nothing outside", () => {
    const geo = geometry();
    const a = obj(0, 1, 1);
    const b = obj(1, 2, 1, 100, 60, "shape");
    const x = geo.headerW + geo.cols.offset(1) + 10;
    // Row 3 is under both: the later one is on top.
    expect(drawingAt(geo, view, [a, b], x, geo.headerH + geo.rows.offset(2) + 5)?.anchor).toBe(1);
    expect(drawingAt(geo, view, [a, b], x, geo.headerH + geo.rows.offset(1) + 5)?.anchor).toBe(0);
    expect(drawingAt(geo, view, [a, b], geo.headerW + 2, geo.headerH + 2)).toBeNull();
    // The headers are in no region.
    expect(drawingAt(geo, view, [a, b], 2, 2)).toBeNull();
  });

  it("follows the scroll", () => {
    const geo = geometry();
    const a = obj(0, 1, 1);
    const scrolled = { ...view, scrollTop: geo.rows.offset(1) };
    const x = geo.headerW + geo.cols.offset(1) + 10;
    expect(drawingAt(geo, scrolled, [a], x, geo.headerH + 5)?.anchor).toBe(0);
  });

  it("a frozen pane is searched first: an object scrolled under it is not hit there", () => {
    const geo = geometry({ rows: 2, cols: 0 });
    const top = obj(0, 0, 1, 100, 30);
    const below = obj(1, 6, 1, 100, 60);
    const scrolled = { ...view, scrollTop: geo.rows.offset(6) - geo.rows.offset(2) + 1 };
    const x = geo.headerW + geo.cols.offset(1) + 10;
    // In the frozen rows the frozen object is hit; the scrolled one under them is not.
    expect(drawingAt(geo, scrolled, [top, below], x, geo.headerH + 5)?.anchor).toBe(0);
    expect(drawingAt(geo, scrolled, [below], x, geo.headerH + 5)).toBeNull();
  });

  it("gives the origin in view pixels inside a region", () => {
    const geo = geometry();
    const c = { from: { row: 1, col: 2, dx: 3, dy: 4 }, width: 10, height: 10 };
    const reg = { x: 0, y: 0, w: 800, h: 600, sx: 5, sy: 7 };
    expect(drawingOrigin(geo, reg, c)).toEqual({ x: geo.headerW + geo.cols.offset(2) + 3 - 5, y: geo.headerH + geo.rows.offset(1) + 4 - 7 });
  });
});

describe("moving and resizing drawings", () => {
  it("finds the corner and side handles and nothing inside", () => {
    const geo = geometry();
    const c = obj(0, 1, 1);
    const x0 = geo.headerW + geo.cols.offset(1);
    const y0 = geo.headerH + geo.rows.offset(1);
    expect(handleAt(geo, view, c, x0 + 1, y0 - 1)).toEqual({ fx: 0, fy: 0 });
    expect(handleAt(geo, view, c, x0 + 100, y0 + 30)).toEqual({ fx: 1, fy: 0.5 });
    expect(handleAt(geo, view, c, x0 + 50, y0 + 60)).toEqual({ fx: 0.5, fy: 1 });
    expect(handleAt(geo, view, c, x0 + 50, y0 + 30)).toBeNull();
    // Within 5 px only.
    expect(handleAt(geo, view, c, x0 + 106, y0 + 30)).toBeNull();
  });

  it("moves a box by two rows and gives its new corners", () => {
    const geo = geometry();
    const start = sheetBox(geo, obj(0, 1, 1));
    const rows2 = geo.rows.offset(3) - geo.rows.offset(1);
    const box = dragBox(geo, start, null, 0, rows2);
    const p = placementOf(geo, box);
    expect(p.from).toEqual({ row: 3, col: 1, dx: 0, dy: 0 });
    expect(p.width).toBe(100);
    expect(p.to.row).toBe(geo.rows.indexAt(box.top + 60));
    expect([p.x, p.y, p.height]).toEqual([box.left, box.top, 60]);
  });

  it("snaps to cell edges with ⌥ and never leaves the sheet", () => {
    const geo = geometry();
    const start = sheetBox(geo, obj(0, 1, 1));
    const snapped = dragBox(geo, start, null, 7, 3, { alt: true });
    expect(snapped.left).toBe(geo.cols.offset(1));
    expect(snapped.top).toBe(geo.rows.offset(1));
    expect(dragBox(geo, start, null, -5000, -5000).left).toBe(0);
    expect(dragBox(geo, start, null, -5000, -5000).top).toBe(0);
  });

  it("resizes from a handle, keeps the aspect ratio with ⇧ and a minimum size", () => {
    const geo = geometry();
    const start = sheetBox(geo, obj(0, 1, 1, 100, 50));
    const wider = dragBox(geo, start, { fx: 1, fy: 0.5 }, 40, 0);
    expect([wider.left, wider.width, wider.height]).toEqual([start.left, 140, 50]);
    const kept = dragBox(geo, start, { fx: 1, fy: 1 }, 100, 0, { shift: true });
    expect([kept.width, kept.height]).toEqual([200, 100]);
    const fromLeft = dragBox(geo, start, { fx: 0, fy: 0 }, 500, 0);
    expect(fromLeft.width).toBe(8);
    expect(fromLeft.left + fromLeft.width).toBe(start.left + 100);
  });

  it("⇧ on a top-left corner follows the taller change; ⇧ on a side handle does nothing extra", () => {
    const geo = geometry();
    const start = sheetBox(geo, obj(0, 4, 4, 100, 50));
    const taller = dragBox(geo, start, { fx: 0, fy: 0 }, 0, -50, { shift: true });
    expect([taller.width, taller.height]).toEqual([200, 100]);
    expect(taller.left + taller.width).toBe(start.left + 100);
    expect(taller.top + taller.height).toBe(start.top + 50);
    const side = dragBox(geo, start, { fx: 1, fy: 0.5 }, 30, 0, { shift: true });
    expect([side.width, side.height]).toEqual([130, 50]);
  });

  it("⌥ snaps the moving edges of a resize to cell edges, never under the minimum", () => {
    const geo = geometry();
    const start = sheetBox(geo, obj(0, 1, 1, 100, 50));
    const r = dragBox(geo, start, { fx: 1, fy: 1 }, 3, 3, { alt: true });
    expect(geo.cols.offset(geo.cols.indexAt(r.left + r.width))).toBe(r.left + r.width);
    expect(geo.rows.offset(geo.rows.indexAt(r.top + r.height))).toBe(r.top + r.height);
    expect(r.left).toBe(start.left);
  });

  it("snaps to the nearer edge of the cell", () => {
    const geo = geometry();
    const a = geo.cols.offset(2);
    const b = geo.cols.offset(3);
    expect(snapToCellEdge(geo.cols, a + 1)).toBe(a);
    expect(snapToCellEdge(geo.cols, b - 1)).toBe(b);
    expect(snapToCellEdge(geo.cols, -10)).toBe(0);
  });

  it("a cell point is the cell and the offset into it, never negative", () => {
    const geo = geometry();
    expect(cellPointAt(geo, geo.cols.offset(2) + 5, geo.rows.offset(3) + 2)).toEqual({ row: 3, col: 2, dx: 5, dy: 2 });
    expect(cellPointAt(geo, -4, -4)).toEqual({ row: 0, col: 0, dx: 0, dy: 0 });
  });

  it("the object placed at a box keeps its other fields", () => {
    const geo = geometry();
    const c = obj(3, 1, 1);
    const p = placedAt(geo, c, { left: geo.cols.offset(2), top: geo.rows.offset(4), width: 50, height: 40 });
    expect(p).toEqual({ ...c, from: { row: 4, col: 2, dx: 0, dy: 0 }, width: 50, height: 40 });
    expect(c.from.row).toBe(1);
  });

  it("takes any geometry with the axes, the headers and the regions", () => {
    const real = geometry();
    const geo: DrawingGeometry = { rows: real.rows, cols: real.cols, headerW: 0, headerH: 0, regions: () => [{ x: 0, y: 0, w: 800, h: 600, sx: 0, sy: 0 }] };
    const c = obj(0, 0, 0, 50, 50);
    expect(drawingAt(geo, view, [c], 10, 10)).toBe(c);
    expect(handleAt(geo, view, c, 50, 50)).toEqual({ fx: 1, fy: 1 });
  });
});
