// Pivot refusals: the host's notice read back from `pivot_<write>_refused[code]: notice`, for
// each write only, trimmed, over several lines; anything else is no refusal.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { PIVOT_REFUSALS, pivotCreateRefusal, pivotEditRefusal, pivotRefusal, pivotRefusalOf, pivotRefusalText, type PivotWrite } from "./pivotRefusal.js";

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

describe("the words of a refusal with a code", () => {
  const LIST = JSON.parse(readFileSync(resolve(__dirname, "../../../schema/pivot-refusals.v1.json"), "utf8")) as { refusals: Array<{ code: string; writes: PivotWrite[]; fields: string[] }> };
  const text = (key: string, params?: Record<string, string>) => key.replace("canvas_pivot_refusal_", "") + (params ? JSON.stringify(params) : "");
  const say = (write: PivotWrite, code: string | null, params?: Record<string, string>) => pivotRefusalText(write, "the host's text", { code, params }, text);

  it("knows the codes of the crate's list, with their writes and values", () => {
    expect(Object.entries(PIVOT_REFUSALS).map(([code, r]) => ({ code, writes: r.writes, fields: r.fields }))).toEqual(LIST.refusals);
  });

  it("has words for every code and write of the list", () => {
    for (const { code, writes, fields } of LIST.refusals) {
      const params = Object.fromEntries(fields.map((f) => [f, `<${f}>`]));
      for (const write of writes) {
        const said = say(write, code, params);
        expect(said, `${code} ${write}`).not.toBe("the host's text");
        for (const f of fields) expect(said, `${code} ${write}`).toContain(`<${f}>`);
      }
    }
  });

  it("takes the values as parameters, by write, and names what the pivot uses", () => {
    expect(say("create", "overlap_pivot", { pivot: "P2", range: "A1:C5" })).toBe('overlap_pivot{"pivot":"P2","range":"A1:C5"}');
    expect(say("edit", "overlap_cell", { cell: "E5" })).toBe('overlap_cell_edit{"cell":"E5"}');
    expect(say("refresh", "source_changed")).toBe('refresh{"feature":"feature_source_changed"}');
    expect(say("edit", "source_changed")).toBe("source_changed_edit{}");
    expect(say("create", "unknown_field")).toBe(`general{"reason":"the host's text"}`);
  });

  it("keeps the host's text without a code, with an unknown one, for another write, or with a value missing", () => {
    expect(pivotRefusalText("edit", "the host's text", undefined, text)).toBe("the host's text");
    for (const code of [null, "", "brand_new", "constructor", "group_labels"]) expect(say("edit", code)).toBe("the host's text");
    expect(say("create", "overlap_pivot", { pivot: "P2" })).toBe("the host's text");
  });
});
