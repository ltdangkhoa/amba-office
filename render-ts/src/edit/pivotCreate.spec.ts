// Create a pivot from the selection, headless: the entry on an editable .xlsx only, the dialog on
// the planned block with its headers, OK sends the choices as one owner edit (date group on the
// first row field, a cell of this sheet or a new sheet), shows the pivot's sheet, and its undo step
// reverts that revision and returns to the source sheet; a host refusal shows the reason; plus the
// input rules and the gates.
import { describe, expect, it, vi } from "vitest";
import type { EditStep } from "./editHistory.js";
import type { PivotCreateInput, PivotCreateTransport, SheetRange, SortPlan } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";
import { createPivotCreate, pivotInput, pivotRangeA1, sheetRef, type PivotChoice, type PivotCreateOptions } from "./pivotCreate.js";

const BLOCK = { firstRow: 0, lastRow: 8, firstCol: 0, lastCol: 3 };
const CHOICE: PivotChoice = { rows: ["Region"], group: "", cols: [], value: "Amount", agg: "sum", filters: [], at: null };

function setup(over: Partial<PivotCreateOptions> = {}) {
  const transport = {
    planSort: vi.fn(async (_s: string, _sel: SheetRange, _r: number, _c: number, _l?: string): Promise<SortPlan | null> => ({ range: BLOCK, header: true, headers: ["Region", "Product", "Date", "Amount "] })),
    createPivot: vi.fn(async (_i: PivotCreateInput, _b: string) => ({ fileVersion: "v2", revisionId: "r1" as string | null, recalculated: 0, sheet: "Pivot", name: "PivotTable1" })),
    revertOwnerEdit: vi.fn(async (_id: string, _b: string) => ({ fileVersion: "v3", revisionId: "r0" })),
  } satisfies PivotCreateTransport;
  const steps: EditStep[] = [];
  const writer: EditWriter = {
    send: (async (call: (b: string) => Promise<{ fileVersion: string }>, _shown?: unknown, refused?: (m: string) => boolean) => {
      try {
        return await call("base");
      } catch (e) {
        refused?.(String(e));
        return null;
      }
    }) as EditWriter["send"],
    record: (s) => void steps.push(s),
  };
  const g = { editable: true, readOnly: false, editing: false, saving: false };
  const notify = vi.fn();
  const showSheet = vi.fn(async (_n: string) => {});
  const openFields = vi.fn();
  const core = createPivotCreate({
    transport,
    writer,
    hasFile: () => true,
    fileName: () => "desk/Source.xlsx",
    sheetName: () => "Data",
    selection: () => ({ firstRow: 2, lastRow: 2, firstCol: 1, lastCol: 1 }),
    active: () => ({ row: 2, col: 1 }),
    locale: () => "vi",
    editable: () => g.editable,
    readOnly: () => g.readOnly,
    editing: () => g.editing,
    saving: () => g.saving,
    showSheet,
    openFields,
    notify,
    ...over,
  });
  return { core, transport, steps, g, notify, showSheet, openFields };
}

describe("pivot create rules", () => {
  it("writes a block with both corners", () => {
    expect(pivotRangeA1(BLOCK)).toBe("A1:D9");
    expect(pivotRangeA1({ firstRow: 4, lastRow: 4, firstCol: 27, lastCol: 27 })).toBe("AB5:AB5");
  });

  it("builds the host input: quoted sheet, date group on the first row, a cell or a new sheet", () => {
    const d = { sheet: "Sales 2024", range: BLOCK, headers: [] };
    expect(sheetRef("Data")).toBe("Data!");
    expect(sheetRef("_x.1")).toBe("_x.1!");
    expect(sheetRef("1st")).toBe("'1st'!");
    expect(sheetRef("O'Neil 2")).toBe("'O''Neil 2'!");
    expect(pivotInput(d, { ...CHOICE, rows: ["Date", "Region"], group: "months", at: " h2 " })).toEqual({
      source: "'Sales 2024'!A1:D9",
      rows: ["Date:months", "Region"],
      cols: [],
      values: [{ field: "Amount", agg: "sum" }],
      filters: [],
      at: "'Sales 2024'!H2",
    });
    expect(pivotInput(d, CHOICE).at).toBeNull();
    expect(pivotInput(d, { ...CHOICE, at: "   " }).at).toBeNull();
  });

  it("gives every value column the one aggregate", () => {
    const d = { sheet: "Data", range: BLOCK, headers: [] };
    expect(pivotInput(d, { ...CHOICE, value: ["Amount", "Qty"], agg: "average" }).values).toEqual([
      { field: "Amount", agg: "average" },
      { field: "Qty", agg: "average" },
    ]);
  });
});

describe("createPivotCreate", () => {
  it("offers the entry on an editable .xlsx only", () => {
    expect(setup().core.menu().map((i) => i.id)).toEqual(["pivot-create"]);
    expect(setup().core.menu()[0]).toMatchObject({ labelKey: "canvas_pivot_create", icon: "mdi:table-pivot", disabled: false });
    expect(setup({ fileName: () => "desk/a.xls" }).core.menu()).toEqual([]);
    expect(setup({ hasFile: () => false }).core.menu()).toEqual([]);
    const { core, g } = setup();
    g.readOnly = true;
    expect(core.menu()[0].disabled).toBe(true);
    g.editable = false;
    expect(core.menu()).toEqual([]);
  });

  it("opens on the planned block with trimmed headers", async () => {
    const { core, transport } = setup();
    const seen: unknown[] = [];
    core.onChange((s) => seen.push(s.dialog));
    await core.open();
    expect(transport.planSort).toHaveBeenCalledWith("Data", { firstRow: 2, lastRow: 2, firstCol: 1, lastCol: 1 }, 2, 1, "vi");
    expect(core.state().dialog).toEqual({ sheet: "Data", range: BLOCK, headers: ["Region", "Product", "Date", "Amount"] });
    expect(seen).toHaveLength(1);
    core.cancel();
    expect(core.state().dialog).toBeNull();
  });

  it("creates as one owner edit, shows the pivot sheet, opens its fields, and undo reverts it", async () => {
    const { core, transport, steps, notify, showSheet, openFields } = setup();
    await core.open();
    expect(await core.confirm(CHOICE)).toBe(true);
    expect(transport.createPivot).toHaveBeenCalledWith(expect.objectContaining({ source: "Data!A1:D9", rows: ["Region"] }), "base");
    expect(notify).toHaveBeenCalledWith("canvas_pivot_created", { sheet: "Pivot" });
    expect(showSheet).toHaveBeenLastCalledWith("Pivot");
    expect(openFields).toHaveBeenCalledWith("Pivot", "PivotTable1");
    expect(core.state().dialog).toBeNull();
    expect(steps).toHaveLength(1);
    expect(steps[0]).toMatchObject({ sheet: "Data", wide: true });
    expect(await steps[0].replay!("before")).toBe(true);
    expect(transport.revertOwnerEdit).toHaveBeenCalledWith("r1", "base");
    expect(showSheet).toHaveBeenLastCalledWith("Data");
    // Redo creates it again; the next undo reverts the new revision.
    transport.createPivot.mockResolvedValueOnce({ fileVersion: "v4", revisionId: "r2", recalculated: 0, sheet: "Pivot", name: "PivotTable1" });
    expect(await steps[0].replay!("after")).toBe(true);
    expect(await steps[0].replay!("before")).toBe(true);
    expect(transport.revertOwnerEdit).toHaveBeenLastCalledWith("r2", "base");
  });

  it("stays on the sheet when the pivot goes on it, and an undo that fails stays put", async () => {
    const { core, transport, steps, showSheet } = setup();
    transport.createPivot.mockResolvedValueOnce({ fileVersion: "v2", revisionId: "r1", recalculated: 0, sheet: "Data", name: "" });
    await core.open();
    expect(await core.confirm({ ...CHOICE, at: "H2" })).toBe(true);
    expect(showSheet).not.toHaveBeenCalled();
    transport.revertOwnerEdit.mockRejectedValueOnce(new Error("conflict"));
    expect(await steps[0].replay!("before")).toBe(false);
    expect(showSheet).not.toHaveBeenCalled();
  });

  it("shows the host's reason on a refusal and records nothing", async () => {
    const { core, transport, steps, notify } = setup();
    transport.createPivot.mockRejectedValue("pivot_create_refused[target_overlap]: Target H2:I5 overlaps data");
    await core.open();
    expect(await core.confirm({ ...CHOICE, at: "B2" })).toBe(false);
    expect(notify).toHaveBeenCalledWith("canvas_pivot_refused", { reason: "Target H2:I5 overlaps data" }, true);
    expect(steps).toHaveLength(0);
  });

  it("refuses to open on a block without data rows or a failed plan", async () => {
    const { core, transport, notify } = setup();
    transport.planSort.mockResolvedValueOnce({ range: { ...BLOCK, lastRow: 0 }, header: true, headers: ["A"] });
    await core.open();
    expect(core.state().dialog).toBeNull();
    expect(notify).toHaveBeenCalledWith("canvas_pivot_create_nothing", undefined, true);
    transport.planSort.mockRejectedValueOnce(new Error("no"));
    await core.open();
    transport.planSort.mockResolvedValueOnce(null);
    await core.open();
    expect(notify).toHaveBeenCalledTimes(3);
    expect(core.state().dialog).toBeNull();
  });

  it("neither opens nor creates while it cannot edit", async () => {
    const { core, g, transport } = setup();
    g.editing = true;
    await core.open();
    expect(transport.planSort).not.toHaveBeenCalled();
    g.editing = false;
    await core.open();
    g.saving = true;
    expect(await core.confirm(CHOICE)).toBe(false);
    expect(core.state().dialog).toBeNull();
    expect(transport.createPivot).not.toHaveBeenCalled();
    // OK without an open dialog writes nothing.
    g.saving = false;
    expect(await core.confirm(CHOICE)).toBe(false);
  });
});
