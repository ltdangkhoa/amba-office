import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it, vi } from "vitest";
import { fakeWorkbook, recordingContext } from "./canvasTestKit.testkit.js";
import { SheetGeometry } from "./geometry.js";
import { chartOrigin, decodeCharts, paintCharts, type ListPainter, type SheetChartSummary, type SheetDrawingJson } from "./sheetDrawings.js";

/** An AMBD list of the given size with no items. */
function ambd(wPt: number, hPt: number): Uint8Array {
  const b = new Uint8Array(4 + 2 + 2 + 8 + 16);
  const v = new DataView(b.buffer);
  b.set([65, 77, 66, 68]);
  v.setUint16(4, 1, true);
  v.setUint16(6, 0, true);
  v.setFloat32(8, wPt, true);
  v.setFloat32(12, hPt, true);
  return b; // strings, fonts, images, items: 0
}

const summary: SheetChartSummary = {
  title: "Doanh thu",
  type: "column_stacked",
  legend: "top_right",
  axisTitles: { category: "Mặt hàng", value: null },
  series: [{ name: "Qty", nameRef: "Data!$B$1", categories: "Data!$A$2:$A$5", values: "Data!$B$2:$B$5" }],
};

function drawing(kind: SheetDrawingJson["kind"], anchor: number, chart?: SheetChartSummary): SheetDrawingJson {
  return {
    id: anchor + 2,
    name: `${kind} ${anchor}`,
    kind,
    from: { row: 1, col: 1, dx: 0, dy: 0 },
    to: null,
    width: 40,
    height: 20,
    native: true,
    anchor,
    ambd: ambd(30, 15),
    ...(chart ? { chart } : {}),
  };
}

describe("decodeCharts", () => {
  it("keeps a chart's summary and leaves it off pictures and shapes", () => {
    const out = decodeCharts([drawing("chart", 0, summary), drawing("picture", 1), drawing("shape", 2)]);
    expect(out.map((c) => c.anchor)).toEqual([0, 1, 2]);
    expect(out[0].chart).toEqual(summary);
    expect(out[1].chart).toBeUndefined();
    expect("chart" in out[2]).toBe(false);
  });

  it("reads the summary from the crate's JSON", () => {
    const json = JSON.stringify({ sheetIndex: 0, drawings: [{ ...drawing("chart", 3, summary), ambd: btoa(String.fromCharCode(...ambd(30, 15))) }], fonts: [] });
    const [c] = decodeCharts(JSON.parse(json).drawings);
    expect(c.anchor).toBe(3);
    expect(c.chart?.type).toBe("column_stacked");
    expect(c.chart?.series[0].values).toBe("Data!$B$2:$B$5");
    expect(c.list.width).toBeCloseTo(30);
  });

  it("decodes drawings from crates that send no summary", () => {
    const old = drawing("chart", 0);
    delete (old as { anchor?: number }).anchor;
    const [c] = decodeCharts([old]);
    expect(c.chart).toBeUndefined();
    expect(c.anchor).toBe(-1);
  });
});

describe("painting drawings", () => {
  /** The crate's display-list fixture, 595 × 842 pt. */
  const GOLDEN = readFileSync(resolve(import.meta.dirname, "../../../tests/fixtures/display_v1.bin")).toString("base64");
  const golden = (over: Partial<SheetDrawingJson> = {}): SheetDrawingJson => ({ ...drawing("chart", 0), from: { row: 2, col: 1, dx: 5, dy: 3 }, width: 595, height: 842, ambd: GOLDEN, ...over });
  function geometry(frozen: { rows: number; cols: number } | null = null) {
    const l = fakeWorkbook([{ name: "S", cells: [{ row: 0, col: 0, value: "x" }], layout: { frozen: frozen ? { ...frozen, topLeft: null } : null } }]).layout(null);
    return SheetGeometry.fromLayout(l);
  }

  it("paints a chart at its anchor cell and moves it with the scroll", () => {
    const geo = geometry();
    const [chart] = decodeCharts([golden({ width: 297.5, height: 421 })]);
    const calls: Array<{ x: number; y: number; scale: number; dpr: number }> = [];
    const paint: ListPainter = (_ctx, _list, o) => calls.push({ x: o.origin!.x, y: o.origin!.y, scale: o.scale!, dpr: o.dpr! });
    const { ctx } = recordingContext();
    const view = { width: 800, height: 600, scrollLeft: 0, scrollTop: 0 };
    expect(paintCharts(ctx, geo, geo.regions(view), [chart], 2, paint)).toBe(1);
    // Column B starts 64 px right of the header, row 3 40 px below it; plus the offsets.
    expect(calls[0]).toEqual({ x: geo.headerW + 64 + 5, y: geo.headerH + 40 + 3, scale: 0.5, dpr: 2 });

    calls.length = 0;
    const scrolled = { ...view, scrollLeft: 30, scrollTop: 25 };
    paintCharts(ctx, geo, geo.regions(scrolled), [chart], 1, paint);
    expect(calls[0]).toMatchObject({ x: geo.headerW + 64 + 5 - 30, y: geo.headerH + 40 + 3 - 25 });
    expect(chartOrigin(geo, geo.regions(scrolled)[0], chart).x).toBe(calls[0].x);

    // Scrolled past it: nothing painted.
    calls.length = 0;
    expect(paintCharts(ctx, geo, geo.regions({ ...view, scrollTop: 2000 }), [chart], 1, paint)).toBe(0);
  });

  it("a chart across frozen panes paints in each pane it crosses, clipped to it", () => {
    const geo = geometry({ rows: 3, cols: 0 });
    const [chart] = decodeCharts([golden({ width: 200, height: 200 })]);
    const paint = vi.fn();
    const { ctx, calls } = recordingContext();
    const regions = geo.regions({ width: 800, height: 600, scrollLeft: 0, scrollTop: 0 });
    expect(regions.map((r) => r.key)).toEqual(["main", "top"]);
    expect(paintCharts(ctx, geo, regions, [chart], 1, paint)).toBe(2);
    const clips = calls.filter((c) => c.op === "rect").map((c) => c.args);
    expect(clips).toEqual(regions.map((r) => [r.x, r.y, r.w, r.h]));
  });

  it("the real painter draws a decoded chart on the grid's context", () => {
    const geo = geometry();
    const [chart] = decodeCharts([golden()]);
    const { ctx, calls } = recordingContext();
    // The golden has an opacity group: the painter asks for a layer the size of the canvas.
    Object.assign(ctx, { canvas: { width: 800, height: 600 } });
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    paintCharts(ctx, geo, geo.regions({ width: 800, height: 600, scrollLeft: 0, scrollTop: 0 }), [chart], 1);
    expect(calls.filter((c) => c.op === "fillRect" || c.op === "fill").length).toBeGreaterThan(0);
  });
});
