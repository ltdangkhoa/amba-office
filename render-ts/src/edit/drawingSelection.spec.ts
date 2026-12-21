// The selection outline and handles of a drawing, the cursor over it, client points at a zoom,
// and the pointer controller over `createDrawingEdit` (one write per gesture).
import { describe, expect, it, vi } from "vitest";
import { fakeWorkbook } from "../grid/canvasTestKit.testkit.js";
import { SheetGeometry } from "../grid/geometry.js";
import { decodeCharts } from "../grid/sheetDrawings.js";
import { createDrawingEdit } from "./drawingEdit.js";
import { drawingLinkAt, type DrawingObject } from "./drawingMove.js";
import { createDrawingPointer, DRAWING_HANDLES, drawingCursor, handleCursor, handleRects, paintDrawingSelection, viewPointOf } from "./drawingSelection.js";
import type { DrawingPlacement, SpreadsheetStructureResult } from "./editTransport.js";

function geometry(frozen: { rows: number; cols: number } | null = null): SheetGeometry {
  const l = fakeWorkbook([{ name: "S", cells: [{ row: 0, col: 0, value: "x" }], layout: { frozen: frozen ? { ...frozen, topLeft: null } : null } }]).layout(null);
  return SheetGeometry.fromLayout(l);
}

const view = { width: 800, height: 600, scrollLeft: 0, scrollTop: 0 };

function obj(anchor: number, row: number, col: number, w = 100, h = 60, kind = "picture"): DrawingObject {
  return { anchor, name: `Object ${anchor}`, kind, from: { row, col, dx: 0, dy: 0 }, width: w, height: h };
}

/** A recording context: the calls in order. */
function recorder() {
  const calls: string[] = [];
  const ctx = new Proxy(
    {},
    {
      get: (_t, k: string) => (k in props ? props[k] : (...args: unknown[]) => calls.push(`${k}(${args.map((a) => (typeof a === "number" ? Math.round(a * 10) / 10 : JSON.stringify(a))).join(",")})`)),
      set: (_t, k: string, v) => {
        props[k] = v;
        calls.push(`${k}=${v}`);
        return true;
      },
    },
  );
  const props: Record<string, unknown> = {};
  return { ctx: ctx as never, calls };
}

describe("selection outline", () => {
  it("has eight handles, corners and edge midpoints, with resize cursors", () => {
    expect(DRAWING_HANDLES).toHaveLength(8);
    expect(DRAWING_HANDLES.some((h) => h.fx === 0.5 && h.fy === 0.5)).toBe(false);
    expect(handleCursor({ fx: 0, fy: 0 })).toBe("nwse-resize");
    expect(handleCursor({ fx: 1, fy: 0 })).toBe("nesw-resize");
    expect(handleCursor({ fx: 0.5, fy: 1 })).toBe("ns-resize");
    expect(handleCursor({ fx: 1, fy: 0.5 })).toBe("ew-resize");
  });

  it("places the handles on the box in view pixels", () => {
    const geo = geometry();
    const c = obj(0, 1, 1);
    const reg = geo.regions(view)[0];
    const rects = handleRects(geo, reg, c, 6);
    const ox = geo.headerW + geo.cols.offset(1) - reg.sx;
    const oy = geo.headerH + geo.rows.offset(1) - reg.sy;
    expect(rects[0]).toMatchObject({ x: ox - 3, y: oy - 3, size: 6 });
    expect(rects[4]).toMatchObject({ x: ox + 100 - 3, y: oy + 60 - 3 });
  });

  it("paints the outline and eight handles once per region crossed, nothing without a selection", () => {
    const geo = geometry();
    const { ctx, calls } = recorder();
    expect(paintDrawingSelection(ctx, geo, view, null)).toBe(0);
    expect(paintDrawingSelection(ctx, geo, view, obj(0, 1, 1))).toBe(1);
    expect(calls.filter((c) => c.startsWith("fillRect"))).toHaveLength(8);
    expect(calls.filter((c) => c.startsWith("clip"))).toHaveLength(1);
    expect(calls.some((c) => c.startsWith("setLineDash"))).toBe(false);
  });

  it("paints into both panes when the object crosses a frozen edge", () => {
    const geo = geometry({ rows: 2, cols: 0 });
    const { ctx, calls } = recorder();
    // Rows 1–6: crosses the frozen top rows and the scrolling rows below.
    expect(paintDrawingSelection(ctx, geo, view, obj(0, 1, 1, 100, geo.rows.offset(6) - geo.rows.offset(1)))).toBe(2);
    expect(calls.filter((c) => c.startsWith("fillRect"))).toHaveLength(16);
  });

  it("dashes the ghost of a drag and keeps the handles on it", () => {
    const geo = geometry();
    const { ctx, calls } = recorder();
    const c = obj(0, 1, 1);
    const ghost = { ...c, from: { row: 4, col: 3, dx: 0, dy: 0 } };
    expect(paintDrawingSelection(ctx, geo, view, c, ghost)).toBe(1);
    expect(calls.filter((x) => x.startsWith("setLineDash"))).toEqual(["setLineDash([4,3])", "setLineDash([])"]);
    const reg = geo.regions(view)[0];
    const h = handleRects(geo, reg, ghost)[0];
    expect(calls).toContain(`fillRect(${Math.round(h.x * 10) / 10},${Math.round(h.y * 10) / 10},7,7)`);
  });
});

describe("cursor and zoom", () => {
  it("shows a resize cursor on a handle, move over an object, nothing elsewhere", () => {
    const geo = geometry();
    const c = obj(0, 1, 1);
    const ox = geo.headerW + geo.cols.offset(1);
    const oy = geo.headerH + geo.rows.offset(1);
    expect(drawingCursor(geo, view, [c], c, ox + 100, oy + 60)).toBe("nwse-resize");
    expect(drawingCursor(geo, view, [c], c, ox + 50, oy)).toBe("ns-resize");
    expect(drawingCursor(geo, view, [c], null, ox + 30, oy + 30)).toBe("move");
    expect(drawingCursor(geo, view, [c], c, ox + 300, oy + 300)).toBeNull();
  });

  it("turns client points into view points at a zoom", () => {
    expect(viewPointOf(150, 90, { left: 50, top: 10 }, 2)).toEqual({ x: 50, y: 40 });
    expect(viewPointOf(150, 90, { left: 50, top: 10 }, 0)).toEqual({ x: 100, y: 80 });
  });
});

describe("pointer controller", () => {
  function setup(zoom = 1) {
    const geo = geometry();
    const pic = obj(0, 1, 1);
    const moves: DrawingPlacement[] = [];
    const deletes: number[] = [];
    const answer = (id: string): SpreadsheetStructureResult => ({ revisionId: id }) as unknown as SpreadsheetStructureResult;
    const record = vi.fn();
    const edit = createDrawingEdit({
      transport: {
        moveDrawing: async (_s, _a, to) => (moves.push(to), answer("r1")),
        deleteDrawing: async (_s, a) => (deletes.push(a), answer("r2")),
        revertOwnerEdit: async () => answer("r3") as never,
      },
      writer: { send: (call: (base: string) => Promise<SpreadsheetStructureResult>) => call("v1"), record } as never,
      geometry: () => geo,
      view: () => view,
      charts: () => [pic],
      sheetName: () => "S",
      editable: () => true,
      readOnly: () => false,
      editing: () => false,
      saving: () => false,
      notify: () => {},
    });
    const repaint = vi.fn();
    const pointer = createDrawingPointer({ edit, rect: () => ({ left: 10, top: 20 }), zoom: () => zoom, repaint });
    const ox = geo.headerW + geo.cols.offset(1);
    const oy = geo.headerH + geo.rows.offset(1);
    const client = (x: number, y: number, keys: { shiftKey?: boolean; altKey?: boolean } = {}) => ({ clientX: 10 + x * zoom, clientY: 20 + y * zoom, shiftKey: !!keys.shiftKey, altKey: !!keys.altKey, button: 0 });
    return { geo, pic, edit, pointer, moves, deletes, record, repaint, ox, oy, client };
  }

  it("a drag at zoom 2 moves the object by view pixels and writes once with one undo step", async () => {
    const t = setup(2);
    expect(t.pointer.down(t.client(t.ox + 20, t.oy + 20))).toBe(true);
    expect(t.edit.state().selected).toBe(t.pic);
    expect(t.repaint).toHaveBeenCalled();
    t.pointer.move(t.client(t.ox + 30, t.oy + 25), t.geo, view, [t.pic]);
    t.pointer.move(t.client(t.ox + 60, t.oy + 40), t.geo, view, [t.pic]);
    expect(t.edit.state().ghost?.width).toBe(100);
    expect(t.pointer.up()).toBe(true);
    await Promise.resolve();
    await Promise.resolve();
    expect(t.moves).toHaveLength(1);
    expect(t.moves[0].x).toBe(t.geo.cols.offset(1) + 40);
    expect(t.moves[0].y).toBe(t.geo.rows.offset(1) + 20);
    expect(t.record).toHaveBeenCalledTimes(1);
  });

  it("a corner drag with Shift keeps the picture's aspect ratio", async () => {
    const t = setup();
    t.pointer.down(t.client(t.ox + 50, t.oy + 30));
    t.pointer.up();
    t.pointer.down(t.client(t.ox + 100, t.oy + 60));
    t.pointer.move(t.client(t.ox + 200, t.oy + 70, { shiftKey: true }), t.geo, view, [t.pic]);
    t.pointer.up();
    await Promise.resolve();
    await Promise.resolve();
    expect(t.moves).toHaveLength(1);
    expect(t.moves[0].width / t.moves[0].height).toBeCloseTo(100 / 60, 5);
  });

  it("ignores a secondary button and a press off any object; Delete removes the selection", async () => {
    const t = setup();
    expect(t.pointer.down({ ...t.client(t.ox + 20, t.oy + 20), button: 2 })).toBe(false);
    expect(t.pointer.down(t.client(t.ox + 400, t.oy + 400))).toBe(false);
    expect(t.pointer.down(t.client(t.ox + 20, t.oy + 20))).toBe(true);
    expect(t.pointer.up()).toBe(true);
    expect(t.moves).toHaveLength(0);
    expect(t.pointer.key({ key: "Delete", shiftKey: false })).toBe(true);
    await Promise.resolve();
    await Promise.resolve();
    expect(t.deletes).toEqual([0]);
    t.pointer.dispose();
  });
});

describe("linked drawings", () => {
  const LINK = { location: "'TOTAL SUMMARY'!A1", place: { sheet: "TOTAL SUMMARY", cell: "A1" } };

  function setup(opts: { follow?: boolean; onLink?: boolean } = {}) {
    const geo = geometry();
    const button: DrawingObject = { ...obj(0, 1, 1, 120, 40, "shape"), link: LINK };
    const plain = obj(1, 6, 1);
    const answer = { revisionId: "r1" } as unknown as SpreadsheetStructureResult;
    const edit = createDrawingEdit({
      transport: { moveDrawing: async () => answer, deleteDrawing: async () => answer, revertOwnerEdit: async () => answer as never },
      writer: { send: (call: (base: string) => Promise<SpreadsheetStructureResult>) => call("v1"), record: vi.fn() } as never,
      geometry: () => geo,
      view: () => view,
      charts: () => [button, plain],
      sheetName: () => "S",
      editable: () => true,
      readOnly: () => false,
      editing: () => false,
      saving: () => false,
      notify: () => {},
    });
    const onLink = vi.fn();
    let follow = opts.follow ?? true;
    const pointer = createDrawingPointer({ edit, rect: () => ({ left: 0, top: 0 }), onLink: opts.onLink === false ? undefined : onLink, followLinks: () => follow });
    const at = (o: DrawingObject) => ({ x: geo.headerW + geo.cols.offset(o.from.col) + 20, y: geo.headerH + geo.rows.offset(o.from.row) + 20 });
    const press = (o: DrawingObject, keys: { ctrlKey?: boolean; metaKey?: boolean } = {}) => {
      const p = at(o);
      const down = pointer.down({ clientX: p.x, clientY: p.y, shiftKey: false, altKey: false, button: 0, ...keys });
      pointer.up();
      return down;
    };
    const cursor = (o: DrawingObject, keys: { ctrlKey?: boolean; metaKey?: boolean } = {}) => {
      const p = at(o);
      return pointer.move({ clientX: p.x, clientY: p.y, shiftKey: false, altKey: false, ...keys }, geo, view, [button, plain]);
    };
    return { geo, button, plain, edit, onLink, press, cursor, setFollow: (f: boolean) => (follow = f) };
  }

  it("the hit test returns the link of the topmost drawing", () => {
    const t = setup();
    const p = { x: t.geo.headerW + t.geo.cols.offset(1) + 5, y: t.geo.headerH + t.geo.rows.offset(1) + 5 };
    expect(drawingLinkAt(t.geo, view, [t.button, t.plain], p.x, p.y)).toEqual({ drawing: t.button, link: LINK });
    // A plain object on top hides the link under it.
    const cover = { ...t.plain, from: t.button.from };
    expect(drawingLinkAt(t.geo, view, [t.button, cover], p.x, p.y)).toBeNull();
    expect(drawingLinkAt(t.geo, view, [t.button], p.x + 500, p.y)).toBeNull();
  });

  it("a plain press follows the link instead of selecting; Ctrl/⌘ + press selects", () => {
    const t = setup();
    expect(t.cursor(t.button)).toBe("pointer");
    expect(t.press(t.button)).toBe(true);
    expect(t.onLink).toHaveBeenCalledWith({ link: LINK, drawing: t.button });
    expect(t.edit.state().selected).toBeNull();
    expect(t.cursor(t.button, { metaKey: true })).toBe("move");
    expect(t.press(t.button, { ctrlKey: true })).toBe(true);
    expect(t.edit.state().selected).toBe(t.button);
    expect(t.onLink).toHaveBeenCalledTimes(1);
    // Once selected it is moved, not followed.
    expect(t.cursor(t.button)).toBe("move");
    expect(t.press(t.button)).toBe(true);
    expect(t.onLink).toHaveBeenCalledTimes(1);
    expect(t.edit.state().selected).toBe(t.button);
  });

  it("an object without a link selects as before", () => {
    const t = setup();
    expect(t.cursor(t.plain)).toBe("move");
    t.press(t.plain);
    expect(t.edit.state().selected).toBe(t.plain);
    expect(t.onLink).not.toHaveBeenCalled();
  });

  it("follows nothing when turned off or without onLink", () => {
    const t = setup();
    t.setFollow(false);
    expect(t.cursor(t.button)).toBe("move");
    t.press(t.button);
    expect(t.edit.state().selected).toBe(t.button);
    expect(t.onLink).not.toHaveBeenCalled();
    const u = setup({ onLink: false });
    expect(u.cursor(u.button)).toBe("move");
    u.press(u.button);
    expect(u.edit.state().selected).toBe(u.button);
    expect(drawingCursor(u.geo, view, [u.button], null, u.geo.headerW + u.geo.cols.offset(1) + 5, u.geo.headerH + u.geo.rows.offset(1) + 5, { links: false })).toBe("move");
  });
});

describe("decoded drawings carry the anchor index", () => {
  // An empty AMBD list (header, no strings, fonts, images or items).
  function emptyList(): Uint8Array {
    const b = new Uint8Array(4 + 2 + 2 + 8 + 16);
    const v = new DataView(b.buffer);
    b.set([65, 77, 66, 68]);
    v.setUint16(4, 1, true);
    v.setFloat32(8, 10, true);
    v.setFloat32(12, 10, true);
    return b;
  }

  it("keeps the anchor and the far corner, -1 when the answer has none", () => {
    const from = { row: 1, col: 2, dx: 0, dy: 0 };
    const to = { row: 5, col: 4, dx: 3, dy: 0 };
    const [a, b] = decodeCharts([
      { id: 2, name: "Picture 1", kind: "picture", from, to, width: 10, height: 10, native: true, anchor: 3, ambd: emptyList() },
      { id: 3, name: "Chart 1", kind: "chart", from, width: 10, height: 10, native: true, ambd: emptyList() },
    ]);
    expect(a.anchor).toBe(3);
    expect(a.to).toEqual(to);
    expect(b.anchor).toBe(-1);
    expect(b.to).toBeNull();
  });
});
