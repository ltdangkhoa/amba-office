// The number and date rule form of a filter column: the draft read from the column's rule, and
// the rule it writes back.
import { describe, expect, it } from "vitest";
import type { FilterColumn } from "./editTransport.js";
import { dateToSerial, FILTER_DATE_MODES, FILTER_NUMBER_MODES, filterRuleDraft, filterRuleOf, serialToDate } from "./filterRule.js";

const col = (over: Partial<FilterColumn>): FilterColumn => ({ col: 1, values: [], blank: false, other: false, ...over });

describe("filterRule", () => {
  it("converts dates to serials and back", () => {
    expect(dateToSerial("2026-11-01")).toBe(46327);
    expect(dateToSerial("1900-03-01")).toBe(61);
    expect(serialToDate(46327.75)).toBe("2026-11-01");
    expect(dateToSerial("01/11/2026")).toBeNull();
  });

  it("writes one or two number conditions, a top 10 or an average", () => {
    const d = filterRuleDraft("number");
    expect(filterRuleOf("number", d)).toBeNull();
    d.conds[0].val = "1000";
    expect(filterRuleOf("number", d)).toEqual({ custom: { and: false, conds: [{ op: "greaterThan", val: "1000" }] } });
    d.conds[1] = { op: "lessThan", val: "5000" };
    expect(filterRuleOf("number", d)).toEqual({ custom: { and: true, conds: [{ op: "greaterThan", val: "1000" }, { op: "lessThan", val: "5000" }] } });
    d.conds[1].val = "abc";
    expect(filterRuleOf("number", d)).toBeNull();
    expect(filterRuleOf("number", { ...d, mode: "top10", n: "5", top: false, percent: true })).toEqual({ top10: { top: false, percent: true, val: 5 } });
    expect(filterRuleOf("number", { ...d, mode: "aboveAverage" })).toEqual({ dynamic: { type: "aboveAverage" } });
  });

  it("reads the column's current rule into the draft", () => {
    const d = filterRuleDraft("date", col({ custom: { and: false, conds: [{ op: "lessThan", val: "46327" }, { op: "greaterThan", val: "46357" }] } }));
    expect(d.and).toBe(false);
    expect(d.conds).toEqual([
      { op: "lessThan", val: "2026-11-01" },
      { op: "greaterThan", val: "2026-12-01" },
    ]);
    expect(filterRuleOf("date", d)).toEqual({ custom: { and: false, conds: [{ op: "lessThan", val: "46327" }, { op: "greaterThan", val: "46357" }] } });
    expect(filterRuleDraft("date", col({ dynamic: { type: "M3" } })).mode).toBe("M3");
    expect(filterRuleDraft("number", col({ top10: { top: true, percent: false, val: 3 } }))).toMatchObject({ mode: "top10", n: "3", top: true });
  });

  it("starts a date form on “equals” and a number form on “greater than”; a mode of the other kind is not taken", () => {
    expect(filterRuleDraft("date").conds[0].op).toBe("equal");
    expect(filterRuleDraft("number").conds[0].op).toBe("greaterThan");
    expect(filterRuleDraft("number", col({ dynamic: { type: "thisMonth" } })).mode).toBe("custom");
    expect(filterRuleDraft("date", col({ dynamic: { type: "aboveAverage" } })).mode).toBe("custom");
  });

  it("refuses a top 10 out of 1–500, a bad date and an empty first condition; skips an empty second one", () => {
    const d = filterRuleDraft("number");
    expect(filterRuleOf("number", { ...d, mode: "top10", n: "0" })).toBeNull();
    expect(filterRuleOf("number", { ...d, mode: "top10", n: "501" })).toBeNull();
    expect(filterRuleOf("number", { ...d, mode: "top10", n: " " })).toBeNull();
    expect(filterRuleOf("number", { ...d, conds: [{ op: "", val: "1" }, { op: "lessThan", val: "2" }] })).toBeNull();
    expect(filterRuleOf("date", { ...filterRuleDraft("date"), conds: [{ op: "equal", val: "2026-13-45x" }, { op: "", val: "" }] })).toBeNull();
    // A number input may hand back a number.
    expect(filterRuleOf("number", { ...d, conds: [{ op: "equal", val: 7 as unknown as string }, { op: "", val: "x" }] })).toEqual({ custom: { and: false, conds: [{ op: "equal", val: "7" }] } });
  });

  it("offers custom, top 10 and the averages for numbers; custom, date buckets, quarters and months for dates", () => {
    expect(FILTER_NUMBER_MODES.map((m) => m.mode)).toEqual(["custom", "top10", "aboveAverage", "belowAverage"]);
    expect(FILTER_DATE_MODES).toHaveLength(14 + 4 + 12);
    expect(FILTER_DATE_MODES.find((m) => m.mode === "Q2")).toEqual({ mode: "Q2", key: "canvas_filter_dyn_quarter", params: { n: 2 } });
    expect(FILTER_DATE_MODES.find((m) => m.mode === "M12")).toEqual({ mode: "M12", key: "canvas_filter_dyn_month", params: { n: 12 } });
  });
});
