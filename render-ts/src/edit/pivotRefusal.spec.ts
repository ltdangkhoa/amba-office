// Pivot refusals: the host's notice read back from `pivot_<write>_refused[code]: notice`, for
// each write only, trimmed, over several lines; anything else is no refusal.
import { describe, expect, it } from "vitest";
import { pivotCreateRefusal, pivotEditRefusal, pivotRefusal, pivotRefusalOf } from "./pivotRefusal.js";

describe("pivot refusals", () => {
  it("reads the notice of each write's refusal", () => {
    expect(pivotRefusal("pivot_refresh_refused[value_sort]: This pivot sorts by value ")).toBe("This pivot sorts by value");
    expect(pivotCreateRefusal("pivot_create_refused[target_overlap]: Target H2:I5 overlaps data")).toBe("Target H2:I5 overlaps data");
    expect(pivotEditRefusal("pivot_edit_refused[target_overlap]: Cell E5 of the target holds data")).toBe("Cell E5 of the target holds data");
    expect(pivotRefusalOf("edit", "pivot_edit_refused[x]: y")).toBe("y");
  });

  it("finds the refusal anywhere in the message and keeps a notice of several lines", () => {
    expect(pivotRefusal("Error: pivot_refresh_refused[date_group]: first line\nsecond line")).toBe("first line\nsecond line");
  });

  it("reads only its own write's refusal, and nothing from other messages", () => {
    expect(pivotRefusal("pivot_create_refused[target_overlap]: no")).toBeNull();
    expect(pivotCreateRefusal("pivot_edit_refused[target_overlap]: no")).toBeNull();
    expect(pivotEditRefusal("pivot_refresh_refused[value_sort]: no")).toBeNull();
    expect(pivotRefusal("busy")).toBeNull();
    // The code is lower-case letters and underscores.
    expect(pivotRefusal("pivot_refresh_refused[Bad-Code]: no")).toBeNull();
    expect(pivotRefusal("pivot_refresh_refused[code] no colon")).toBeNull();
  });
});
