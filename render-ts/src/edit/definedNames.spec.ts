// What a text in the name box means, which name a formula of a sheet reads, and a change as one undo step.
import { describe, expect, it, vi } from "vitest";
import { canBeName, createDefinedNames, findName, nameOfCells, typedPlace, type NameItem } from "./definedNames.js";
import { createFormulaHintList } from "./formulaHintList.js";

const NAMES: NameItem[] = [
  { name: "Rate", sheet: null, refersTo: "=0.1", target: null },
  { name: "Sales", sheet: null, refersTo: "=Data!$B$2:$B$5", target: { sheet: "Data", range: "B2:B5" } },
  { name: "sales", sheet: "Plan", refersTo: "=Plan!$A$1", target: { sheet: "Plan", range: "A1" } },
];

describe("defined names", () => {
  it("reads a typed place", () => {
    expect(typedPlace("$b$2:c4")).toEqual({ sheet: null, range: "B2:C4" });
    expect(typedPlace("'Q 1''s'!A1")).toEqual({ sheet: "Q 1's", range: "A1" });
    expect(typedPlace("Data!B:C")).toEqual({ sheet: "Data", range: "B1:C1048576" });
    expect(typedPlace("3:4")).toEqual({ sheet: null, range: "A3:XFD4" });
    for (const t of ["Sales", "A1:", "ZZZ1", "A0", "", "A1:B2:C3"]) expect(typedPlace(t), t).toBeNull();
  });

  it("knows what may be a name", () => {
    for (const t of ["Sales", "_x", "Tỷ_giá", "売上", "Q1.total", "\\a", "ABCD1"]) expect(canBeName(t), t).toBe(true);
    for (const t of ["", "2x", "a b", "A1", "B:C", "R", "c", "R1C1", "a-b", "x".repeat(256)]) expect(canBeName(t), t).toBe(false);
  });

  it("takes the name of the sheet before the one of the workbook", () => {
    expect(findName(NAMES, " SALES ", "Plan")).toBe(NAMES[2]);
    expect(findName(NAMES, "sales", "Data")).toBe(NAMES[1]);
    expect(findName(NAMES, "gone", "Data")).toBeUndefined();
    expect(nameOfCells(NAMES, "Data", "B2:B5")).toBe(NAMES[1]);
    expect(nameOfCells(NAMES, "Data", "B2")).toBeUndefined();
  });

  it("writes a change as one undo step, which redo makes again", async () => {
    const steps: { replay: (side: "before" | "after") => Promise<boolean> }[] = [];
    let revision = 0;
    const editName = vi.fn(async () => ({ fileVersion: "v", revisionId: `r${++revision}` }));
    const revertOwnerEdit = vi.fn(async () => ({ fileVersion: "v", revisionId: "back" }));
    const notify = vi.fn();
    let editing = false;
    const edit = createDefinedNames({
      transport: { readNames: async () => NAMES, editName, revertOwnerEdit },
      writer: { send: (call: (base: string) => Promise<unknown>) => call("base"), record: (s: never) => void steps.push(s) } as never,
      sheetName: () => "Data",
      editable: () => true,
      readOnly: () => false,
      editing: () => editing,
      saving: () => false,
      notify,
    });
    const change = { change: "delete", name: "Rate", sheet: null } as const;
    expect(await edit.change(change)).toBe(true);
    expect(editName).toHaveBeenLastCalledWith(change, "base");
    expect(steps).toHaveLength(1);
    await steps[0].replay("before");
    expect(revertOwnerEdit).toHaveBeenLastCalledWith("r1", "base");
    await steps[0].replay("after");
    await steps[0].replay("before");
    expect(revertOwnerEdit).toHaveBeenLastCalledWith("r2", "base");
    editing = true;
    expect(await edit.change(change)).toBe(false);
    expect(notify).toHaveBeenCalledWith("canvas_edit_busy_notice");
    expect(steps).toHaveLength(1);
  });
});

describe("defined names in the function list", () => {
  function list(start: string, names: string[]) {
    let draft = start;
    const model = createFormulaHintList({
      session: { editing: () => ({}), draft: () => draft, setDraft: (d: string) => (draft = d) } as never,
      measure: () => ({ caret: draft.length, anchor: null }),
      placeCaret: () => {},
      names: () => names,
    });
    model.syncCaret();
    const key = (k: string) => model.onKey({ key: k, preventDefault: () => {} } as never);
    return { model, key, draft: () => draft };
  }

  it("offers them with the functions and inserts the name alone", () => {
    const l = list("=2*Tỷ", ["Tỷ_giá", "Sales"]);
    expect(l.model.matches().map((m) => m.name)).toEqual(["Tỷ_giá"]);
    expect(l.key("Tab")).toBe(true);
    expect(l.draft()).toBe("=2*Tỷ_giá");
  });

  it("lets Enter end the formula once the name is there", () => {
    const l = list("=rate", ["Rate", "Rate_2"]);
    expect(l.model.matches().slice(0, 2).map((m) => [m.name, m.kind])).toEqual([["Rate", "name"], ["RATE", undefined]]);
    expect(l.key("Enter")).toBe(false);
    l.key("ArrowDown");
    expect(l.key("Enter")).toBe(true);
    expect(l.draft()).toBe("=RATE(");
  });
});
