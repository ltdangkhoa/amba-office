import { describe, expect, it } from "vitest";
import { Axis } from "./axis.js";
import { SheetGeometry, type ViewState } from "./geometry.js";
import { anchoredScroll, clampPct, clientToView, stepPct, viewToClient, wheelZoom, ZOOM_PRESETS } from "./zoomMath.js";

describe("zoom steps", () => {
  it("keeps the percentage whole and inside Excel's 10–400 range", () => {
    expect(clampPct(149.6)).toBe(150);
    expect(clampPct(3)).toBe(10);
    expect(clampPct(900)).toBe(400);
    expect(clampPct(NaN)).toBe(100);
    expect(clampPct(-5)).toBe(100);
  });

  it("⌘+ / ⌘− step through the presets and stop at the ends", () => {
    expect(stepPct(100, 1)).toBe(125);
    expect(stepPct(125, 1)).toBe(150);
    expect(stepPct(200, 1)).toBe(300);
    expect(stepPct(400, 1)).toBe(400);
    expect(stepPct(100, -1)).toBe(75);
    expect(stepPct(50, -1)).toBe(25);
    expect(stepPct(10, -1)).toBe(10);
    // Between presets (a file saved at 70 %): the next one in the direction asked.
    expect(stepPct(70, 1)).toBe(75);
    expect(stepPct(70, -1)).toBe(50);
  });

  it("the presets are the seven of the format bar", () => {
    expect([...ZOOM_PRESETS]).toEqual([50, 75, 90, 100, 125, 150, 200]);
  });

  it("the wheel or pinch zooms in when scrolled up and out when down", () => {
    expect(wheelZoom(1, -10)).toBeGreaterThan(1);
    expect(wheelZoom(1, 10)).toBeLessThan(1);
    expect(wheelZoom(1, 0)).toBe(1);
    expect(wheelZoom(3.95, -25)).toBe(4);
    expect(wheelZoom(0.12, 25)).toBe(0.1);
  });

  it("is proportional to the zoom it starts from, not a fixed step", () => {
    // The same pinch is the same ratio at 50 % and at 300 % (it used to be ±1 point each).
    expect(wheelZoom(0.5, -5) / 0.5).toBeCloseTo(wheelZoom(3, -5) / 3, 10);
    expect(wheelZoom(3, -5) - 3).toBeGreaterThan(6 * (wheelZoom(0.5, -5) - 0.5) - 1e-9);
  });

  it("adds tiny pinch deltas up without rounding them away, and out undoes in", () => {
    let z = 1;
    for (let i = 0; i < 40; i++) z = wheelZoom(z, -0.5);
    expect(z).toBeCloseTo(Math.exp(0.2), 10);
    for (let i = 0; i < 40; i++) z = wheelZoom(z, 0.5);
    expect(z).toBeCloseTo(1, 10);
  });

  it("caps one event, so a mouse notch is a step and not a jump", () => {
    expect(wheelZoom(1, -100)).toBeCloseTo(Math.exp(0.25), 10);
  });
});

const geometry = () => new SheetGeometry({ rows: new Axis(1000, 20), cols: new Axis(50, 80), frozenRows: 2, frozenCols: 1 });

describe("hit-testing at 50 / 100 / 200 %", () => {
  const origin = { x: 40, y: 120 };
  const view = (z: number): ViewState => ({ width: 800 / z, height: 400 / z, scrollLeft: 0, scrollTop: 0 });

  it("a click maps to the same cell whatever the zoom, and back", () => {
    const geo = geometry();
    for (const z of [0.5, 1, 2]) {
      const v = view(z);
      // The centre of cell (5, 3) in view pixels, as the overlay draws it.
      const [box] = geo.boxes({ firstRow: 5, lastRow: 5, firstCol: 3, lastCol: 3 }, v);
      const centre = { x: box.left + box.width / 2, y: box.top + box.height / 2 };
      const client = viewToClient(centre, origin, z);
      expect(client.x).toBeCloseTo(origin.x + centre.x * z);
      const back = clientToView(client, origin, z);
      expect(back.x).toBeCloseTo(centre.x);
      expect(back.y).toBeCloseTo(centre.y);
      expect(geo.hit(back.x, back.y, v)).toMatchObject({ area: "cell", row: 5, col: 3 });
    }
  });

  it("the headers are hit at every zoom", () => {
    const geo = geometry();
    for (const z of [0.5, 1, 2]) {
      const v = view(z);
      const col = clientToView(viewToClient({ x: geo.headerW + 80 * 3 + 10, y: geo.headerH / 2 }, origin, z), origin, z);
      expect(geo.hit(col.x, col.y, v)).toMatchObject({ area: "colHeader", col: 3 });
      const row = clientToView(viewToClient({ x: geo.headerW / 2, y: geo.headerH + 20 + 5 }, origin, z), origin, z);
      expect(geo.hit(row.x, row.y, v)).toMatchObject({ area: "rowHeader", row: 1 });
    }
  });

  it("frozen cells stay under the same screen point while the sheet is scrolled", () => {
    const geo = geometry();
    for (const z of [0.5, 1, 2]) {
      const still = view(z);
      const scrolled: ViewState = { ...still, scrollLeft: 400, scrollTop: 300 };
      // Cell (1, 0) is in the frozen corner: scrolling never moves it.
      const [a] = geo.boxes({ firstRow: 1, lastRow: 1, firstCol: 0, lastCol: 0 }, still);
      const [b] = geo.boxes({ firstRow: 1, lastRow: 1, firstCol: 0, lastCol: 0 }, scrolled);
      expect(b.left).toBe(a.left);
      expect(b.top).toBe(a.top);
      const p = clientToView(viewToClient({ x: a.left + 5, y: a.top + 5 }, origin, z), origin, z);
      expect(geo.hit(p.x, p.y, scrolled)).toMatchObject({ area: "cell", row: 1, col: 0 });
    }
  });
});

describe("wheel zoom anchored at the pointer", () => {
  const free = () => new SheetGeometry({ rows: new Axis(1000, 20), cols: new Axis(50, 80) });
  const frozen = () => new SheetGeometry({ rows: new Axis(1000, 20), cols: new Axis(50, 80), frozenRows: 2, frozenCols: 2 });
  const view = (z: number, left: number, top: number): ViewState => ({ width: 1200 / z, height: 800 / z, scrollLeft: left, scrollTop: top });
  /** The cell and the sheet point (content pixels) under the screen position `at`, as the grid's hit-test reads it. */
  function sheetPoint(geo: SheetGeometry, at: { x: number; y: number }, z: number, left: number, top: number) {
    const p = clientToView(at, { x: 0, y: 0 }, z);
    const hit = geo.hit(p.x, p.y, view(z, left, top));
    return {
      area: hit.area,
      row: "row" in hit ? hit.row : -1,
      col: "col" in hit ? hit.col : -1,
      x: p.x < geo.headerW + geo.frozenW ? p.x : p.x + left,
      y: p.y < geo.headerH + geo.frozenH ? p.y : p.y + top,
    };
  }
  const zoomAt = (geo: SheetGeometry, at: { x: number; y: number }, z: number, next: number, left: number, top: number) => ({
    left: anchoredScroll(left, at.x, z, next, geo.headerW + geo.frozenW),
    top: anchoredScroll(top, at.y, z, next, geo.headerH + geo.frozenH),
  });

  it("no freeze: the sheet point under the pointer stays under it at every step", () => {
    const geo = free();
    const at = { x: 500, y: 400 };
    for (const [z, next] of [[1, 1.25], [1.25, 2], [2, 1], [1, 0.5]] as const) {
      const before = sheetPoint(geo, at, z, 640, 700);
      const s = zoomAt(geo, at, z, next, 640, 700);
      const after = sheetPoint(geo, at, next, s.left, s.top);
      expect(after.row).toBe(before.row);
      expect(after.col).toBe(before.col);
      expect(after.x).toBeCloseTo(before.x, 6);
      expect(after.y).toBeCloseTo(before.y, 6);
    }
  });

  it("freeze rows and columns: the point in the scrolling pane stays, the frozen cells do not move", () => {
    const geo = frozen();
    const at = { x: 600 * 1.25, y: 300 * 1.25 }; // well inside the scrolling pane at 125 %
    const before = sheetPoint(geo, at, 1.25, 400, 500);
    const s = zoomAt(geo, at, 1.25, 1.5, 400, 500);
    const after = sheetPoint(geo, at, 1.5, s.left, s.top);
    expect(before.area).toBe("cell");
    expect(after.row).toBe(before.row);
    expect(after.col).toBe(before.col);
    expect(after.x).toBeCloseTo(before.x, 6);
    expect(after.y).toBeCloseTo(before.y, 6);
    // Cell (0, 0) is frozen: its view position does not depend on the scroll.
    const [a] = geo.boxes({ firstRow: 0, lastRow: 0, firstCol: 0, lastCol: 0 }, view(1.25, 400, 500));
    const [b] = geo.boxes({ firstRow: 0, lastRow: 0, firstCol: 0, lastCol: 0 }, view(1.5, s.left, s.top));
    expect([b.left, b.top]).toEqual([a.left, a.top]);
  });

  it("the pointer over a frozen area anchors at the pane edge: its first cell stays at the edge", () => {
    const geo = frozen();
    const edgeX = geo.headerW + geo.frozenW;
    const edgeY = geo.headerH + geo.frozenH;
    const z = 2;
    // Over the frozen corner, a header or a frozen strip the scroll does not change ...
    expect(anchoredScroll(300, 10, z, 1, edgeX)).toBe(300);
    expect(anchoredScroll(300, edgeX * z - 1, z, 1, edgeX)).toBe(300);
    // ... and the first scrolling cell is the same one at the pane edge before and after.
    const before = sheetPoint(geo, { x: edgeX * z + 2, y: edgeY * z + 2 }, z, 300, 200);
    const s = { left: anchoredScroll(300, 10, z, 1, edgeX), top: anchoredScroll(200, 5, z, 1, edgeY) };
    const after = sheetPoint(geo, { x: edgeX + 1, y: edgeY + 1 }, 1, s.left, s.top);
    expect(after.col).toBe(before.col);
    expect(after.row).toBe(before.row);
    // Just past the edge the point under the pointer is held again.
    expect(anchoredScroll(300, edgeX * z + 20, z, 1, edgeX)).toBeCloseTo(300 + (edgeX * z + 20) / 2 - (edgeX * z + 20), 9);
  });

  it("a point the wider frozen area would cover goes to the pane edge instead", () => {
    const geo = frozen();
    const edge = geo.headerW + geo.frozenW;
    const cursor = edge * 1.25 + 10; // just right of the pane edge at 125 %
    // At 200 % the frozen area reaches past the pointer: the point lands on the edge, not under it.
    const s = anchoredScroll(400, cursor, 1.25, 2, edge);
    expect(s).toBeCloseTo(400 + cursor / 1.25 - edge, 9);
    const before = sheetPoint(geo, { x: cursor, y: 600 }, 1.25, 400, 0);
    const after = sheetPoint(geo, { x: edge * 2 + 1e-6, y: 600 }, 2, s, 0);
    expect(after.x).toBeCloseTo(before.x, 6);
  });

  it("clamps at scroll 0 when zooming out near the origin, and leaves the scroll alone when the zoom does not change", () => {
    const geo = free();
    expect(anchoredScroll(10, 800, 2, 1, geo.headerW)).toBe(0); // 10 + 400 - 800 < 0
    expect(anchoredScroll(0, 500, 1, 0.5, geo.headerW)).toBe(0);
    expect(anchoredScroll(123, 500, 1.5, 1.5, geo.headerW)).toBeCloseTo(123, 9);
    expect(anchoredScroll(50, 500, 0, 1, 0)).toBe(50); // a broken zoom leaves the scroll alone
  });
});
