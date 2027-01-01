import { describe, expect, it, vi } from "vitest";
import { condColor, condHex, createCondFormat, type CondKind } from "./condFormat.js";
import { COND_TYPES, condDraftOf, condKindOf, iconPoints, newCondDraft, setIconSet, setScaleSize } from "./condFormatDraft.js";

describe("the form of a conditional format", () => {
  it("makes the rule it was made from", () => {
    const filled = { a: "1,5", b: "3", text: "x", formula: "=A1>2" };
    for (const type of COND_TYPES) {
      const kind = condKindOf({ ...newCondDraft(type), ...filled })!;
      expect(kind, type).toBeTruthy();
      expect(condKindOf(condDraftOf(kind)!), type).toEqual(kind);
    }
    for (const average of ["below", "aboveEqual", "below2"] as const) {
      const kind = condKindOf({ ...newCondDraft("average"), average })!;
      expect(condDraftOf(kind)?.average).toBe(average);
    }
    expect(condDraftOf({ type: "other", rule_type: "x" })).toBeNull();
  });

  it("makes none while something is missing", () => {
    const made = (over: object) => condKindOf({ ...newCondDraft(), ...over });
    expect(made({ a: " " })).toBeNull();
    expect(made({ a: "1", operator: "between" })).toBeNull();
    expect(made({ type: "text" })).toBeNull();
    expect(made({ type: "formula", formula: " = " })).toBeNull();
    for (const rank of ["0", "1.5", "x", "1001"]) expect(made({ type: "rank", rank }), rank).toBeNull();
    expect(made({ type: "rank", rank: "101", percent: true })).toBeNull();
    const d = newCondDraft("scale");
    d.points.scale[1].val = "";
    expect(condKindOf(d)).toBeNull();
  });

  it("keeps the thresholds in step with the colours and icons", () => {
    const d = newCondDraft("scale");
    setScaleSize(d, 2);
    expect([d.points.scale.map((p) => p.kind), d.scaleColors]).toEqual([["min", "max"], ["F8696B", "63BE7B"]]);
    setScaleSize(d, 3);
    expect(d.points.scale.map((p) => p.kind)).toEqual(["min", "percentile", "max"]);
    d.points.icons[1].val = "40";
    setIconSet(d, "3Flags");
    expect(d.points.icons[1].val).toBe("40");
    setIconSet(d, "5Arrows");
    expect(d.points.icons).toEqual(iconPoints(5));
    expect(d.points.icons.map((p) => p.val)).toEqual(["0", "20", "40", "60", "80"]);
  });

  it("holds colours as the file's rules do", () => {
    expect(condColor("FF0000").rgb).toBe(0xff0000ff);
    expect(condHex(condColor("0012AB"))).toBe("0012AB");
  });
});

describe("createCondFormat", () => {
  const kind: CondKind = { type: "duplicates", unique: false };
  function setup(over: object = {}) {
    let n = 0;
    const steps: { replay?: (side: "before" | "after") => Promise<boolean> }[] = [];
    const transport = {
      condFormats: vi.fn(async () => []),
      editCondFormats: vi.fn(async () => ({ fileVersion: "v", revisionId: `r${++n}` })),
      revertOwnerEdit: vi.fn(async () => ({ fileVersion: "v", revisionId: "u" })),
    };
    const notify = vi.fn();
    let mark = "a";
    const o = { transport, writer: { send: (call: (base: string) => unknown) => call("v0"), record: (s: never) => steps.push(s) }, sheetName: () => "S", fileMark: () => mark,
      editable: () => true, readOnly: () => false, editing: () => false, saving: () => false, notify, ...over };
    return { core: createCondFormat(o as never), transport, steps, notify, change: () => (mark = "b") };
  }

  it("writes once, and undoes and redoes that write", async () => {
    const { core, transport, steps } = setup();
    expect(await core.run({ change: "add", range: "A1", rule: kind, stopIfTrue: false })).toBe(true);
    expect(transport.editCondFormats).toHaveBeenCalledWith("S", expect.objectContaining({ change: "add" }), "v0");
    await steps[0].replay!("before");
    expect(transport.revertOwnerEdit).toHaveBeenLastCalledWith("r1", "v0");
    await steps[0].replay!("after");
    await steps[0].replay!("before");
    expect(transport.revertOwnerEdit).toHaveBeenLastCalledWith("r2", "v0");
  });

  it("does not write over a file that changed since, nor while another write runs", async () => {
    const changed = setup();
    const at = changed.core.here();
    changed.change();
    expect(await changed.core.run({ change: "clear" }, at)).toBe(false);
    expect(changed.notify).toHaveBeenCalledWith("canvas_edit_conflict");
    const busy = setup({ saving: () => true });
    expect(await busy.core.run({ change: "clear" })).toBe(false);
    expect(busy.notify).toHaveBeenCalledWith("canvas_edit_busy_notice");
    expect(busy.transport.editCondFormats).not.toHaveBeenCalled();
  });
});
