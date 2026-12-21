import { describe, expect, it } from "vitest";
import { decodeCharts, type SheetChartSummary, type SheetDrawingJson } from "./sheetDrawings.js";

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
