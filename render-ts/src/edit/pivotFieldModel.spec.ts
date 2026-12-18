// Pivot field panel moves: the checkbox's default zone, drags between and within zones,
// keyboard nudges, value menus, grouping, the host input with group removal, and the small
// readers (chip field, use, zone length, same state).
import { describe, expect, it } from "vitest";
import type { PivotPanel } from "./editTransport.js";
import { AGGS, ZONES, addTo, chipField, isUsed, moveChip, nudge, removeAt, sameState, setAgg, setFormat, setGroup, stateOf, toEditInput, toggleField, zoneLength } from "./pivotFieldModel.js";

const PANEL: PivotPanel = {
  sheet: "Pivot",
  name: "PivotTable1",
  location: "A3:B7",
  fields: [
    { name: "Region", kind: "text" },
    { name: "Product", kind: "text" },
    { name: "Date", kind: "date" },
    { name: "Amount", kind: "number" },
  ],
  rows: [{ field: "Region", group: null }],
  cols: [],
  values: [{ field: "Amount", agg: "sum", name: "Sum of Amount", format: null }],
  filters: [],
  layout: "compact",
  totals: true,
  notice: null,
};

describe("pivot field model", () => {
  it("a checkbox puts text in the rows and numbers in the values, and unticking removes everywhere", () => {
    let s = toggleField(stateOf(PANEL), "Product", "text", true);
    expect(s.rows.map((a) => a.field)).toEqual(["Region", "Product"]);
    s = toggleField(s, "Amount", "number", true);
    expect(s).toEqual(toggleField(stateOf(PANEL), "Product", "text", true));
    s = toggleField(s, "Region", "text", false);
    expect(s.rows.map((a) => a.field)).toEqual(["Product"]);
    expect(toggleField(s, "Amount", "number", false).values).toEqual([]);
    // A date goes to the rows too; a ticked field already used stays the same state.
    expect(toggleField(stateOf(PANEL), "Date", "date", true).rows.map((a) => a.field)).toEqual(["Region", "Date"]);
    const same = stateOf(PANEL);
    expect(toggleField(same, "Region", "text", true)).toBe(same);
  });

  it("drags a field between zones without placing it twice", () => {
    let s = addTo(stateOf(PANEL), "Product", { zone: "cols", index: 0 });
    expect(s.cols).toEqual([{ field: "Product", group: null }]);
    s = moveChip(s, { zone: "cols", index: 0 }, { zone: "rows", index: 0 });
    expect(s.rows.map((a) => a.field)).toEqual(["Product", "Region"]);
    expect(s.cols).toEqual([]);
    s = moveChip(s, { zone: "rows", index: 1 }, { zone: "filters", index: 0 });
    expect([s.rows.map((a) => a.field), s.filters]).toEqual([["Product"], ["Region"]]);
    // A text field dropped on the values counts.
    s = moveChip(s, { zone: "filters", index: 0 }, { zone: "values", index: 1 }, "text");
    expect(s.filters).toEqual([]);
    expect(s.values[1]).toEqual({ field: "Region", agg: "count", format: null });
    // A value dragged to an axis leaves the values; a number on the values sums.
    s = moveChip(s, { zone: "values", index: 1 }, { zone: "cols", index: 0 });
    expect([s.values.map((v) => v.field), s.cols]).toEqual([["Amount"], [{ field: "Region", group: null }]]);
    expect(addTo(s, "Amount", { zone: "values", index: 9 }, "number").values.map((v) => v.agg)).toEqual(["sum", "sum"]);
  });

  it("keeps a field's grouping when it moves to the other axis", () => {
    const s = setGroup(addTo(stateOf(PANEL), "Date", { zone: "rows", index: 1 }), { zone: "rows", index: 1 }, "years");
    expect(addTo(s, "Date", { zone: "cols", index: 0 }).cols).toEqual([{ field: "Date", group: "years" }]);
  });

  it("reorders within a zone by drag and by arrow keys", () => {
    let s = addTo(stateOf(PANEL), "Product", { zone: "rows", index: 1 });
    s = moveChip(s, { zone: "rows", index: 0 }, { zone: "rows", index: 2 });
    expect(s.rows.map((a) => a.field)).toEqual(["Product", "Region"]);
    s = nudge(s, { zone: "rows", index: 1 }, -1);
    expect(s.rows.map((a) => a.field)).toEqual(["Region", "Product"]);
    expect(nudge(s, { zone: "rows", index: 1 }, 1)).toBe(s);
    expect(nudge(s, { zone: "rows", index: 0 }, -1)).toBe(s);
    expect(nudge(s, { zone: "rows", index: 0 }, 1).rows.map((a) => a.field)).toEqual(["Product", "Region"]);
    // A chip that is not there moves nothing.
    expect(moveChip(s, { zone: "cols", index: 3 }, { zone: "rows", index: 0 })).toBe(s);
  });

  it("value menus, removal and grouping", () => {
    let s = setAgg(stateOf(PANEL), 0, "average");
    s = setFormat(s, 0, " #,##0 ");
    expect(s.values[0]).toEqual({ field: "Amount", agg: "average", format: "#,##0" });
    expect(setFormat(s, 0, "  ").values[0].format).toBeNull();
    expect(setFormat(s, 0, null).values[0].format).toBeNull();
    s = setGroup(s, { zone: "rows", index: 0 }, "quarters");
    expect(s.rows[0].group).toBe("quarters");
    expect(setGroup(s, { zone: "values", index: 0 }, "years")).toBe(s);
    expect(removeAt(s, { zone: "values", index: 0 }).values).toEqual([]);
  });

  it("never changes the state it is given", () => {
    const s = stateOf(PANEL);
    const before = JSON.stringify(s);
    setAgg(s, 0, "max");
    removeAt(s, { zone: "rows", index: 0 });
    moveChip(s, { zone: "rows", index: 0 }, { zone: "cols", index: 0 });
    setGroup(s, { zone: "rows", index: 0 }, "years");
    expect(JSON.stringify(s)).toBe(before);
    // stateOf copies the panel and drops the value captions.
    expect(s.rows[0]).not.toBe(PANEL.rows[0]);
    expect(s.values[0]).toEqual({ field: "Amount", agg: "sum", format: null });
  });

  it("the host input names groups and asks to remove a saved one", () => {
    const saved: PivotPanel = { ...PANEL, rows: [{ field: "Date", group: "quarters" }] };
    let s = stateOf(saved);
    expect(toEditInput(s, saved).rows).toEqual(["Date:quarters"]);
    s = setGroup(s, { zone: "rows", index: 0 }, null);
    const input = toEditInput({ ...s, layout: "tabular", totals: false }, saved);
    expect(input).toEqual({
      sheet: "Pivot",
      name: "PivotTable1",
      rows: [{ field: "Date", group: null }],
      cols: [],
      values: [{ field: "Amount", agg: "sum", format: null }],
      filters: [],
      layout: "tabular",
      totals: false,
    });
  });

  it("reads chips, use and zone lengths, and compares states", () => {
    const s = addTo(stateOf(PANEL), "Product", { zone: "filters", index: 0 });
    expect(chipField(s, { zone: "filters", index: 0 })).toBe("Product");
    expect(chipField(s, { zone: "rows", index: 0 })).toBe("Region");
    expect(chipField(s, { zone: "values", index: 0 })).toBe("Amount");
    expect(chipField(s, { zone: "cols", index: 0 })).toBeUndefined();
    expect(["Region", "Product", "Amount", "Date"].map((f) => isUsed(s, f))).toEqual([true, true, true, false]);
    expect(ZONES.map((z) => zoneLength(s, z))).toEqual([1, 0, 1, 1]);
    expect(sameState(s, stateOf(PANEL))).toBe(false);
    expect(sameState(stateOf(PANEL), stateOf(PANEL))).toBe(true);
    expect(ZONES).toEqual(["filters", "cols", "rows", "values"]);
    expect(AGGS).toEqual(["sum", "count", "average", "min", "max"]);
  });
});
