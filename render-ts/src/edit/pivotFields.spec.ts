// The pivot field panel, headless: changes wait for the pause and go as one owner edit with one
// undo step; deferred updates hold them until apply; a refusal shows the host's reason and puts the
// panel back; the cell menu offers the panel inside a pivot only; plus the gates, an unreadable
// panel, changes made during a write, redo, close and injected timers.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { EditStep } from "./editHistory.js";
import type { PivotEditInput, PivotFieldsTransport, PivotInfo, PivotPanel } from "./editTransport.js";
import type { EditWriter } from "./pasteFlow.js";
import { addTo, setAgg, setGroup, toggleField } from "./pivotFieldModel.js";
import { createPivotFields, PIVOT_FIELDS_DEBOUNCE_MS, type PivotFieldsOptions } from "./pivotFields.js";

const PANEL: PivotPanel = {
  sheet: "Pivot",
  name: "PivotTable1",
  location: "A3:B7",
  fields: [
    { name: "Region", kind: "text" },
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
const AT: PivotInfo = { sheet: "Pivot", name: "PivotTable1", location: "A3:B7", refreshable: true, notice: null };

type Res = { fileVersion: string; revisionId: string | null; recalculated: number };

function setup(at: PivotInfo | null = null, over: Partial<PivotFieldsOptions> = {}) {
  const transport = {
    pivotPanel: vi.fn(async (_s: string, _n: string) => ({ fileVersion: "v1", panel: PANEL })),
    editPivot: vi.fn(async (_i: PivotEditInput, _b: string): Promise<Res> => ({ fileVersion: "v2", revisionId: "r1", recalculated: 0 })),
    revertOwnerEdit: vi.fn(async (_id: string, _b: string) => ({ fileVersion: "v3", revisionId: "r0" })),
  } satisfies PivotFieldsTransport;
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
  const g = { editable: true, readOnly: false };
  const notify = vi.fn();
  const changed = vi.fn();
  const core = createPivotFields({
    transport,
    writer,
    hasFile: () => true,
    editable: () => g.editable,
    readOnly: () => g.readOnly,
    pivotAt: () => at,
    changed,
    notify,
    ...over,
  });
  return { core, transport, steps, g, notify, changed };
}

describe("createPivotFields", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("offers the field panel only on a cell inside a pivot of an editable file", async () => {
    expect(setup().core.menu()).toEqual([]);
    const { core, transport } = setup(AT);
    expect(core.menu()).toEqual([expect.objectContaining({ id: "pivot-fields", labelKey: "canvas_pivot_fields", icon: "mdi:table-cog" })]);
    core.menu()[0].run();
    await vi.waitFor(() => expect(core.state().saved).toEqual(PANEL));
    expect(transport.pivotPanel).toHaveBeenCalledWith("Pivot", "PivotTable1");
    const off = setup(AT);
    off.g.editable = false;
    expect(off.core.menu()).toEqual([]);
  });

  it("debounces quick changes into one edit with one undo step", async () => {
    const { core, transport, steps, changed } = setup();
    await core.open("Pivot", "PivotTable1");
    core.change((s) => addTo(s, "Region", { zone: "cols", index: 0 }));
    core.change((s) => setAgg(s, 0, "average"));
    await vi.advanceTimersByTimeAsync(200);
    expect(transport.editPivot).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(150);
    expect(transport.editPivot).toHaveBeenCalledTimes(1);
    const input = transport.editPivot.mock.calls[0][0];
    expect(input.cols).toEqual(["Region"]);
    expect(input.values).toEqual([{ field: "Amount", agg: "average", format: null }]);
    expect(steps).toHaveLength(1);
    expect(changed).toHaveBeenCalledTimes(1);
    // Undo: the step reverts that revision and reads the panel again.
    expect(await steps[0].replay!("before")).toBe(true);
    expect(transport.revertOwnerEdit).toHaveBeenCalledWith("r1", "base");
    expect(transport.pivotPanel).toHaveBeenCalledTimes(3);
    expect(changed).toHaveBeenCalledTimes(2);
    // Redo writes the same state again; the next undo reverts its revision.
    transport.editPivot.mockResolvedValueOnce({ fileVersion: "v4", revisionId: "r2", recalculated: 0 });
    expect(await steps[0].replay!("after")).toBe(true);
    expect(transport.editPivot.mock.calls[1][0]).toEqual(input);
    expect(await steps[0].replay!("before")).toBe(true);
    expect(transport.revertOwnerEdit).toHaveBeenLastCalledWith("r2", "base");
  });

  it("a field that groups another one, unticked and ticked again, goes with its saved grouping", async () => {
    const { core, transport } = setup();
    // Years over Date, both groupings of the one date column.
    const fields: PivotPanel["fields"] = [{ name: "Date", kind: "date" }, { name: "Years", kind: "group" }, { name: "Amount", kind: "number" }];
    const rows = [{ field: "Years", group: "years" }, { field: "Date", group: "months" }];
    transport.pivotPanel.mockResolvedValue({ fileVersion: "v1", panel: { ...PANEL, fields, rows } });
    await core.open("Pivot", "PivotTable1");
    core.change((s) => toggleField(s, "Years", "group", false));
    core.change((s) => toggleField(s, "Years", "group", true));
    expect(core.state().state!.rows).toEqual([rows[1], rows[0]]);
    await vi.advanceTimersByTimeAsync(PIVOT_FIELDS_DEBOUNCE_MS);
    expect(transport.editPivot.mock.calls[0][0].rows).toEqual(["Date:months", "Years:years"]);

    // By way of the filters as well; back where it was there is nothing to write.
    core.change((s) => addTo(s, "Years", { zone: "filters", index: 0 }));
    core.change((s) => addTo(s, "Years", { zone: "cols", index: 0 }));
    await vi.advanceTimersByTimeAsync(PIVOT_FIELDS_DEBOUNCE_MS);
    expect(transport.editPivot.mock.calls[1][0].cols).toEqual(["Years:years"]);
    core.change((s) => toggleField(s, "Years", "group", false));
    core.change((s) => addTo(s, "Years", { zone: "rows", index: 0 }));
    await vi.advanceTimersByTimeAsync(PIVOT_FIELDS_DEBOUNCE_MS);
    expect(transport.editPivot).toHaveBeenCalledTimes(2);

    // The date itself can still be ungrouped.
    core.change((s) => setGroup(s, { zone: "rows", index: 1 }, null));
    await vi.advanceTimersByTimeAsync(PIVOT_FIELDS_DEBOUNCE_MS);
    expect(transport.editPivot.mock.calls[2][0].rows).toEqual(["Years:years", { field: "Date", group: null }]);
  });

  it("holds changes while deferred and writes them once on apply", async () => {
    const { core, transport } = setup();
    await core.open("Pivot", "PivotTable1");
    core.setDeferred(true);
    core.change((s) => setAgg(s, 0, "max"));
    core.change((s) => setAgg(s, 0, "min"));
    await vi.advanceTimersByTimeAsync(1000);
    expect(transport.editPivot).not.toHaveBeenCalled();
    await core.apply();
    expect(transport.editPivot).toHaveBeenCalledTimes(1);
    expect(transport.editPivot.mock.calls[0][0].values[0].agg).toBe("min");
  });

  it("turning deferred off writes what is held; opening another pivot turns it off", async () => {
    const { core, transport } = setup();
    await core.open("Pivot", "PivotTable1");
    core.setDeferred(true);
    core.change((s) => setAgg(s, 0, "max"));
    core.setDeferred(false);
    await vi.waitFor(() => expect(transport.editPivot).toHaveBeenCalledTimes(1));
    core.setDeferred(true);
    await core.open("Pivot", "PivotTable1");
    expect(core.state().deferred).toBe(false);
  });

  it("a refusal shows the reason and returns to the saved pivot", async () => {
    const { core, transport, notify, steps } = setup();
    await core.open("Pivot", "PivotTable1");
    transport.editPivot.mockRejectedValueOnce("pivot_edit_refused[target_overlap]: Cell E5 of the target holds data");
    core.change((s) => addTo(s, "Region", { zone: "cols", index: 0 }));
    await vi.advanceTimersByTimeAsync(400);
    expect(notify).toHaveBeenCalledWith("canvas_pivot_refused", { reason: "Cell E5 of the target holds data" }, true);
    expect(core.state().state?.cols).toEqual([]);
    expect(steps).toHaveLength(0);
    expect(core.state().busy).toBe(false);
  });

  it("writes a change made during a write right after it", async () => {
    const { core, transport, steps } = setup();
    await core.open("Pivot", "PivotTable1");
    let finish!: (r: Res) => void;
    transport.editPivot.mockImplementationOnce(() => new Promise((r) => (finish = r)));
    core.change((s) => setAgg(s, 0, "max"));
    await vi.advanceTimersByTimeAsync(PIVOT_FIELDS_DEBOUNCE_MS);
    expect(core.state().busy).toBe(true);
    core.change((s) => setAgg(s, 0, "min"));
    // A second write waits for the first.
    expect(await core.apply()).toBe(false);
    finish({ fileVersion: "v2", revisionId: "r1", recalculated: 0 });
    await vi.waitFor(() => expect(transport.editPivot).toHaveBeenCalledTimes(2));
    expect(transport.editPivot.mock.calls[1][0].values[0].agg).toBe("min");
    await vi.waitFor(() => expect(steps).toHaveLength(2));
  });

  it("does not write a change that waited into a changed file: a notice, and the panel is read again", async () => {
    let mark = "a";
    const { core, transport, notify } = setup(null, { fileMark: () => mark });
    await core.open("Pivot", "PivotTable1");
    core.change((s) => setAgg(s, 0, "max"));
    mark = "b";
    core.change((s) => setAgg(s, 0, "min"));
    await vi.advanceTimersByTimeAsync(PIVOT_FIELDS_DEBOUNCE_MS);
    expect(transport.editPivot).not.toHaveBeenCalled();
    expect(notify.mock.calls).toEqual([["canvas_edit_conflict", undefined, true]]);
    expect(transport.pivotPanel).toHaveBeenCalledTimes(2);
    expect(core.state().state?.values[0].agg).toBe("sum");
    // The next change is one of the file as it is now.
    core.change((s) => setAgg(s, 0, "min"));
    await vi.advanceTimersByTimeAsync(PIVOT_FIELDS_DEBOUNCE_MS);
    expect(transport.editPivot).toHaveBeenCalledTimes(1);
    // The pivot is gone: the panel closes, with that one notice.
    core.change((s) => setAgg(s, 0, "max"));
    mark = "c";
    transport.pivotPanel.mockRejectedValueOnce("gone");
    await core.apply();
    expect([core.state().saved, notify.mock.calls.length]).toEqual([null, 2]);
  });

  it("ignores changes while read-only, without a panel, or when nothing changes", async () => {
    const { core, g, transport } = setup();
    core.change((s) => setAgg(s, 0, "max"));
    expect(core.state().state).toBeNull();
    await core.open("Pivot", "PivotTable1");
    g.readOnly = true;
    core.change((s) => setAgg(s, 0, "max"));
    g.readOnly = false;
    const seen: unknown[] = [];
    core.onChange((s) => seen.push(s));
    core.change((s) => s);
    expect(seen).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(1000);
    expect(await core.apply()).toBe(false);
    expect(transport.editPivot).not.toHaveBeenCalled();
  });

  it("says when the panel cannot be read, and reads nothing without a file", async () => {
    const { core, transport, notify } = setup();
    transport.pivotPanel.mockRejectedValueOnce(new Error("gone"));
    await core.open("Pivot", "PivotTable1");
    expect(notify).toHaveBeenCalledWith("canvas_pivot_fields_unreadable", undefined, true);
    expect(core.state().state).toBeNull();
    const nofile = setup(null, { hasFile: () => false });
    await nofile.core.open("Pivot", "PivotTable1");
    expect(nofile.transport.pivotPanel).not.toHaveBeenCalled();
  });

  it("close drops the panel and a change waiting for its pause", async () => {
    const { core, transport } = setup();
    await core.open("Pivot", "PivotTable1");
    core.change((s) => setAgg(s, 0, "max"));
    core.close();
    await vi.advanceTimersByTimeAsync(1000);
    expect(transport.editPivot).not.toHaveBeenCalled();
    expect(core.state()).toMatchObject({ saved: null, state: null });
  });

  it("uses the host's timers and pause", async () => {
    const timers: Array<{ fn: () => void; ms: number }> = [];
    const cleared: unknown[] = [];
    const { core, transport } = setup(null, {
      debounceMs: 50,
      setTimer: (fn, ms) => timers.push({ fn, ms }),
      clearTimer: (h) => void cleared.push(h),
    });
    await core.open("Pivot", "PivotTable1");
    core.change((s) => setAgg(s, 0, "max"));
    core.change((s) => setAgg(s, 0, "min"));
    expect(timers.map((t) => t.ms)).toEqual([50, 50]);
    expect(cleared).toEqual([1]);
    timers[1].fn();
    await vi.waitFor(() => expect(transport.editPivot).toHaveBeenCalledTimes(1));
  });
});
