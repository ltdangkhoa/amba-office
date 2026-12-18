// Pivot refresh, headless: the cell menu offers "refresh pivot" only inside a pivot, a pivot the
// host refuses is off with its reason, a refresh is one owner edit whose undo step reverts its
// revision, a host refusal shows the reason, the file menu refreshes all, other formats list
// nothing; plus the rules (the pivot at a cell, the formats, the label) and the list's races.
import { describe, expect, it, vi } from "vitest";
import type { EditStep } from "./editHistory.js";
import type { PivotInfo, PivotList, PivotTransport } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";
import { createPivotRefresh, pivotAt, pivotFormat, pivotMenuLabel, type PivotRefreshOptions } from "./pivotRefresh.js";

const SALES: PivotInfo = { sheet: "Pivot", name: "PivotTable1", location: "A3:G11", refreshable: true, notice: null };
const DATED: PivotInfo = { sheet: "Pivot", name: "ByMonth", location: "J3:L9", refreshable: false, notice: "This pivot groups dates" };
const ELSEWHERE: PivotInfo = { sheet: "Other", name: "P2", location: "A1:C5", refreshable: true, notice: null };

/** A writer like a host's edit history: `send` runs the call on the base version, a refusal goes to `refused`. */
function fakeWriter() {
  const steps: EditStep[] = [];
  const writer: EditWriter & { send: ReturnType<typeof vi.fn> } = {
    send: vi.fn(async (call: (b: string) => Promise<{ fileVersion: string }>, _shown?: unknown, refused?: (m: string) => boolean) => {
      try {
        return await call("base");
      } catch (e) {
        refused?.(String(e));
        return null;
      }
    }) as never,
    record: (s) => void steps.push(s),
  };
  return { writer, steps };
}

async function setup(pivots: PivotInfo[], over: Partial<PivotRefreshOptions> = {}) {
  const transport = {
    listPivots: vi.fn(async (): Promise<PivotList> => ({ fileVersion: "v1", pivots })),
    refreshPivot: vi.fn(async (_s: string, _n: string | null, _b: string) => ({ fileVersion: "v2", revisionId: "r1" as string | null, recalculated: 0 })),
    revertOwnerEdit: vi.fn(async (_id: string, _b: string) => ({ fileVersion: "v3", revisionId: "r0" })),
  } satisfies PivotTransport;
  const { writer, steps } = fakeWriter();
  const g = { editable: true, readOnly: false, editing: false, saving: false, active: { row: 4, col: 1 }, file: "desk/Sales.xlsx" };
  const notify = vi.fn();
  const core = createPivotRefresh({
    transport,
    writer,
    hasFile: () => true,
    fileName: () => g.file,
    sheetName: () => "Pivot",
    active: () => g.active,
    editable: () => g.editable,
    readOnly: () => g.readOnly,
    editing: () => g.editing,
    saving: () => g.saving,
    notify,
    ...over,
  });
  await core.load();
  return { core, transport, writer, steps, g, notify };
}

describe("pivot refresh rules", () => {
  it("finds the pivot of the sheet that holds a cell", () => {
    const list = [SALES, DATED, ELSEWHERE];
    expect(pivotAt(list, "Pivot", { row: 2, col: 0 })).toBe(SALES);
    expect(pivotAt(list, "Pivot", { row: 10, col: 6 })).toBe(SALES);
    expect(pivotAt(list, "Pivot", { row: 11, col: 6 })).toBeNull();
    expect(pivotAt(list, "Pivot", { row: 5, col: 10 })).toBe(DATED);
    expect(pivotAt(list, "Other", { row: 0, col: 0 })).toBe(ELSEWHERE);
    expect(pivotAt(list, undefined, { row: 0, col: 0 })).toBeNull();
    expect(pivotAt([{ ...SALES, location: "not a range" }], "Pivot", { row: 4, col: 1 })).toBeNull();
  });

  it("has pivots in .xlsx and .xlsm only", () => {
    expect(pivotFormat("a/b.xlsx")).toBe(true);
    expect(pivotFormat("B.XLSM")).toBe(true);
    expect(pivotFormat("b.xls")).toBe(false);
    expect(pivotFormat("b.xlsb")).toBe(false);
    expect(pivotFormat("b.csv")).toBe(false);
  });

  it("puts the host's reason after a label", () => {
    expect(pivotMenuLabel("Refresh", null)).toBe("Refresh");
    expect(pivotMenuLabel("Refresh", "groups dates")).toBe("Refresh — groups dates");
    expect(pivotMenuLabel("Refresh", "")).toBe("Refresh — ");
  });
});

describe("createPivotRefresh", () => {
  it("offers refresh pivot only on a cell inside a pivot", async () => {
    const { core, g } = await setup([SALES]);
    expect(core.menu().map((i) => i.id)).toEqual(["pivot-refresh"]);
    expect(core.menu()[0]).toMatchObject({ labelKey: "canvas_pivot_refresh", reason: null, icon: "mdi:table-refresh", disabled: false });
    g.active = { row: 20, col: 1 };
    expect(core.menu()).toEqual([]);
  });

  it("disables a refused pivot with the host's reason", async () => {
    const { core, g } = await setup([SALES, DATED]);
    g.active = { row: 5, col: 10 };
    const [item] = core.menu();
    expect(item.disabled).toBe(true);
    expect(item.reason).toBe("This pivot groups dates");
    expect(core.fileAction()).toMatchObject({ disabled: true, reason: "ByMonth: This pivot groups dates" });
    // A refused pivot without a reason still shows the separator.
    const bare = await setup([{ ...DATED, notice: null }]);
    bare.g.active = { row: 5, col: 10 };
    expect(bare.core.menu()[0].reason).toBe("");
  });

  it("refreshes as one owner edit whose undo reverts the revision and whose redo refreshes again", async () => {
    const { core, transport, steps, notify } = await setup([SALES]);
    core.menu()[0].run();
    await vi.waitFor(() => expect(steps).toHaveLength(1));
    expect(transport.refreshPivot).toHaveBeenCalledWith("Pivot", "PivotTable1", "base");
    expect(notify).toHaveBeenCalledWith("canvas_pivot_refreshed");
    expect(await steps[0].replay!("before")).toBe(true);
    expect(transport.revertOwnerEdit).toHaveBeenCalledWith("r1", "base");
    transport.refreshPivot.mockResolvedValueOnce({ fileVersion: "v4", revisionId: "r2", recalculated: 0 });
    expect(await steps[0].replay!("after")).toBe(true);
    expect(transport.refreshPivot).toHaveBeenCalledTimes(2);
    expect(await steps[0].replay!("before")).toBe(true);
    expect(transport.revertOwnerEdit).toHaveBeenLastCalledWith("r2", "base");
  });

  it("shows the host's refusal reason and records nothing", async () => {
    const { core, transport, steps, notify } = await setup([SALES]);
    transport.refreshPivot.mockRejectedValue("pivot_refresh_refused[value_sort]: This pivot sorts by value");
    expect(await core.refresh("PivotTable1")).toBe(false);
    expect(notify).toHaveBeenCalledWith("canvas_pivot_refused", { reason: "This pivot sorts by value" }, true);
    expect(steps).toHaveLength(0);
  });

  it("the file menu refreshes every pivot of the sheet, and offers nothing without pivots", async () => {
    const { core, transport } = await setup([SALES, ELSEWHERE]);
    const action = core.fileAction()!;
    expect(action).toMatchObject({ disabled: false, reason: null, tipKey: "canvas_pivot_refresh_all_tip" });
    action.run();
    await vi.waitFor(() => expect(transport.refreshPivot).toHaveBeenCalledWith("Pivot", null, "base"));
    const none = await setup([ELSEWHERE]);
    expect(none.core.fileAction()).toBeNull();
  });

  it("does not list pivots of other formats or without a file", async () => {
    const { core, transport } = await setup([SALES], { fileName: () => "desk/Sales.xls" });
    expect(transport.listPivots).not.toHaveBeenCalled();
    expect(core.fileAction()).toBeNull();
    const nofile = await setup([SALES], { hasFile: () => false });
    expect(nofile.transport.listPivots).not.toHaveBeenCalled();
    expect(nofile.core.state().pivots).toEqual([]);
  });

  it("keeps only the newest list, and an unreadable list is empty", async () => {
    const { core, transport } = await setup([SALES]);
    let first!: (l: PivotList) => void;
    transport.listPivots.mockImplementationOnce(() => new Promise((r) => (first = r)));
    transport.listPivots.mockResolvedValueOnce({ fileVersion: "v2", pivots: [DATED] });
    const a = core.load();
    const b = core.load();
    await b;
    first({ fileVersion: "v1", pivots: [SALES] });
    await a;
    expect(core.state().pivots).toEqual([DATED]);
    transport.listPivots.mockRejectedValueOnce(new Error("gone"));
    await core.load();
    expect(core.state().pivots).toEqual([]);
  });

  it("refreshes nothing while read-only, editing, saving or not editable; the entries say so", async () => {
    const { core, g, transport } = await setup([SALES]);
    g.readOnly = true;
    expect(core.menu()[0].disabled).toBe(true);
    expect(core.fileAction()!.disabled).toBe(true);
    expect(await core.refresh(null)).toBe(false);
    g.readOnly = false;
    g.editing = true;
    expect(await core.refresh(null)).toBe(false);
    g.editing = false;
    g.saving = true;
    expect(core.fileAction()!.disabled).toBe(true);
    expect(await core.refresh(null)).toBe(false);
    g.saving = false;
    g.editable = false;
    expect(await core.refresh(null)).toBe(false);
    expect(transport.refreshPivot).not.toHaveBeenCalled();
  });

  it("keeps no undo step without a revision", async () => {
    const { core, transport, steps } = await setup([SALES]);
    transport.refreshPivot.mockResolvedValueOnce({ fileVersion: "v2", revisionId: null, recalculated: 0 });
    expect(await core.refresh("PivotTable1")).toBe(true);
    expect(steps).toHaveLength(0);
  });

  it("announces each new list until unsubscribed", async () => {
    const { core } = await setup([SALES]);
    const seen: unknown[] = [];
    const off = core.onChange((s) => seen.push(s.pivots));
    await core.load();
    expect(seen).toEqual([[SALES]]);
    off();
    await core.load();
    expect(seen).toHaveLength(1);
  });
});
