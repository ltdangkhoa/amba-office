import { describe, expect, it } from "vitest";
import { colLetters, ruleLabel } from "./sortFilter";

describe("colLetters", () => {
  it("names 1-based columns as A1 references do", () => {
    expect([1, 2, 26, 27, 52, 53, 702, 703, 16384].map(colLetters)).toEqual(["A", "B", "Z", "AA", "AZ", "BA", "ZZ", "AAA", "XFD"]);
    expect(colLetters(0)).toBe("");
  });
});

describe("ruleLabel", () => {
  it("maps a model's canvas_ keys to the package's and keeps the package's own", () => {
    expect(ruleLabel("canvas_filter_op_eq")).toBe("filter_op_eq");
    expect(ruleLabel("canvas_filter_dyn_month")).toBe("filter_dyn_month");
    expect(ruleLabel("filter_mode_top10")).toBe("filter_mode_top10");
  });
});
