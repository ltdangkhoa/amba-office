// Chart edits: each one owner edit through `editChart` with one undo step; the crate op it
// stands for.
import { describe, expect, it } from "vitest";
import { CHART_TYPE_NAMES, createChartEdit } from "./chartEdit.js";
import { chartEditOp, type ChartEditRequest, type SpreadsheetStructureResult } from "./editTransport.js";

function setup(canEdit = true) {
  const sent: [string, number, ChartEditRequest][] = [];
  const reverted: string[] = [];
  const steps: { replay: (side: "before" | "after") => Promise<boolean> }[] = [];
  let n = 0;
  const answer = () => ({ fileVersion: `v${++n}`, revisionId: `r${n}` }) as unknown as SpreadsheetStructureResult;
  const edit = createChartEdit({
    transport: {
      editChart: async (sheet, anchor, req) => (sent.push([sheet, anchor, req]), answer()),
      revertOwnerEdit: async (id) => (reverted.push(id), answer()) as never,
    },
    writer: {
      send: (call: (base: string) => Promise<SpreadsheetStructureResult>) => call("base"),
      record: (s: never) => steps.push(s),
    } as never,
    sheetName: () => "Data",
    canEdit: () => canEdit,
  });
  return { edit, sent, reverted, steps };
}

describe("chart edits", () => {
  it("sends each edit as its op on the chart's anchor", async () => {
    const t = setup();
    expect(await t.edit.setTitle(2, "Doanh thu")).toBe(true);
    await t.edit.setTitle(2, null);
    await t.edit.setType(2, "bar_stacked");
    await t.edit.setSeriesRange(2, 0, "B2:B5", "A2:A5");
    await t.edit.setSeriesRange(2, 1, "C2:C5", undefined, "Giá");
    await t.edit.setLegend(2, "bottom");
    await t.edit.setAxisTitle(2, "value", "Đồng");
    expect(t.sent.map((s) => s[2])).toEqual([
      { op: "set_chart_title", text: "Doanh thu" },
      { op: "set_chart_title", text: null },
      { op: "set_chart_type", type: "bar_stacked" },
      { op: "set_chart_series_range", series: 0, values: "B2:B5", categories: "A2:A5" },
      { op: "set_chart_series_range", series: 1, values: "C2:C5", name: "Giá" },
      { op: "set_chart_legend", position: "bottom" },
      { op: "set_axis_title", axis: "value", text: "Đồng" },
    ]);
    expect(t.sent.every((s) => s[0] === "Data" && s[1] === 2)).toBe(true);
    expect(chartEditOp("Data", 2, { op: "set_chart_legend", position: null })).toEqual({ op: "set_chart_legend", position: null, sheet: "Data", anchor: 2 });
  });

  it("records one undo step per edit: undo reverts its revision, redo sends it again", async () => {
    const t = setup();
    await t.edit.setType(0, "line");
    expect(t.steps).toHaveLength(1);
    expect(await t.steps[0].replay("before")).toBe(true);
    expect(t.reverted).toEqual(["r1"]);
    expect(await t.steps[0].replay("after")).toBe(true);
    expect(t.sent).toHaveLength(2);
  });

  it("writes nothing when the file cannot be edited or the object has no anchor", async () => {
    const t = setup(false);
    expect(await t.edit.setTitle(0, "x")).toBe(false);
    const u = setup();
    expect(await u.edit.setTitle(-1, "x")).toBe(false);
    expect(t.sent.length + u.sent.length).toBe(0);
  });

  it("lists the crate's fifteen chart types", () => {
    expect(CHART_TYPE_NAMES).toHaveLength(15);
    expect(new Set(CHART_TYPE_NAMES).size).toBe(15);
  });
});
