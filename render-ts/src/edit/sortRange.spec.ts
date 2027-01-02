// The sort, headless, over a fake file and a real edit history: the plan (busy while it runs),
// the quick sort and its undo step, the "Sort…" dialog, refusals, read-only and the menu entries.
import type { OfficeLocale } from "./numberLocale.js";
import { describe, expect, it } from "vitest";
import type { CellRect } from "../grid/geometry.js";
import { createEditHistory } from "./editHistory.js";
import type { SheetRange, SortPlan, SortTransport } from "./editTransport.js";
import { createSortRange, sortedRows, sortFilterRefusalKey, sortKeyCol, type SortRangeOptions } from "./sortRange.js";

const rect = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol) => ({ firstRow, firstCol, lastRow, lastCol });

/** A fake file: every accepted write bumps the version and keeps a revision. */
function setup(over: Partial<SortRangeOptions> = {}) {
  let version = 1;
  const calls = {
    plans: [] as Array<[string, SheetRange, number, number, OfficeLocale | undefined]>,
    sorts: [] as Array<[string, SheetRange, number, boolean, boolean, string]>,
    reverts: [] as Array<[string, string]>,
  };
  const f = {
    plan: { range: rect(0, 0, 9, 2), header: true, headers: ["Name", "Qty", "Price"] } as SortPlan | null | Promise<SortPlan | null>,
    planFails: false,
    refuse: null as unknown,
    revision: true,
    slow: false,
    /** The rows are in order: the host writes nothing and answers the version it was sent. */
    inOrder: false,
  };
  const transport: SortTransport & { writeCells(): Promise<never> } = {
    async writeCells(): Promise<never> {
      throw new Error("not used");
    },
    async planSort(sheet, selection, row, col, locale) {
      calls.plans.push([sheet, selection, row, col, locale]);
      if (f.planFails) throw new Error("gone");
      return f.plan;
    },
    async sort(sheet, range, keyCol, descending, header, base) {
      calls.sorts.push([sheet, range, keyCol, descending, header, base]);
      if (f.slow) await new Promise((r) => setTimeout(r, 10));
      if (f.refuse) {
        const e = f.refuse;
        f.refuse = null;
        throw e;
      }
      if (f.inOrder) return { fileVersion: base, revisionId: null, recalculated: 0 };
      version++;
      return { fileVersion: `v${version}`, revisionId: f.revision ? `rev${version - 1}` : null, recalculated: 0 };
    },
    async revertOwnerEdit(id, base) {
      calls.reverts.push([id, base]);
      version++;
      return { fileVersion: `v${version}`, revisionId: `undo${version}` };
    },
  };
  const historyNotices: string[] = [];
  const history = createEditHistory({ transport, fileVersion: () => "v1", sheetName: () => "KQKD", reload: () => {}, notify: (k) => historyNotices.push(k) });
  const g = { sel: rect(1, 1) as CellRect, active: { row: 1, col: 1 }, editable: true, readOnly: false, editing: false, sheet: "KQKD" as string | undefined, hasFile: true };
  const notices: Array<[string, Record<string, string | number> | undefined, boolean | undefined]> = [];
  const sort = createSortRange({
    transport,
    writer: history,
    sheetName: () => g.sheet,
    locale: () => "vi",
    selection: () => g.sel,
    active: () => g.active,
    hasFile: () => g.hasFile,
    editable: () => g.editable,
    readOnly: () => g.readOnly,
    editing: () => g.editing,
    saving: () => history.state().saving,
    setSaving: (v) => history.setSaving(v),
    notify: (k, p, warn) => notices.push([k, p, warn]),
    ...over,
  });
  const states: unknown[] = [];
  sort.onChange((s) => states.push(s));
  return { sort, transport, history, calls, f, g, notices, historyNotices, states };
}

describe("sort rules (pure)", () => {
  it("names the host's refusals", () => {
    expect(sortFilterRefusalKey("sort refused [merged]: A1:B2 …")).toBe("canvas_sort_refused_merged");
    expect(sortFilterRefusalKey("ops[0]: sort refused [table]: x")).toBe("canvas_sort_refused_table");
    expect(sortFilterRefusalKey("sort refused [array]: x")).toBe("canvas_sort_refused_array");
    expect(sortFilterRefusalKey("sort refused [empty]: x")).toBe("canvas_sort_refused_empty");
    expect(sortFilterRefusalKey("filter refused [table]: x")).toBe("canvas_filter_refused_table");
    expect(sortFilterRefusalKey("filter refused [empty]: x")).toBe("canvas_filter_refused_empty");
    expect(sortFilterRefusalKey("sort refused [other]: x")).toBeNull();
    expect(sortFilterRefusalKey("filter refused [merged]: x")).toBeNull();
    expect(sortFilterRefusalKey("bad formula")).toBeNull();
  });

  it("sorts by the active cell's column kept inside the block, and counts the rows that move", () => {
    const r = rect(2, 1, 11, 3);
    expect(sortKeyCol(r, 2)).toBe(2);
    expect(sortKeyCol(r, 0)).toBe(1);
    expect(sortKeyCol(r, 9)).toBe(3);
    expect(sortedRows({ range: r, header: true })).toBe(9);
    expect(sortedRows({ range: r, header: false })).toBe(10);
  });
});

describe("createSortRange", () => {
  it("keeps the grid busy while the block is planned, then sorts as one undo step", async () => {
    const { sort, history, calls, f, g, notices } = setup();
    g.active = { row: 1, col: 5 };
    let planned!: (p: SortPlan) => void;
    f.plan = new Promise((r) => (planned = r));
    const done = sort.quick(false);
    expect(history.state().saving).toBe(true);
    expect(sort.canEdit()).toBe(false);
    planned({ range: rect(0, 0, 9, 2), header: true, headers: [] });
    expect(await done).toBe(true);
    expect(calls.plans).toEqual([["KQKD", rect(1, 1), 1, 5, "vi"]]);
    // The active column is outside the block: the key is the block's last column.
    expect(calls.sorts).toEqual([["KQKD", rect(0, 0, 9, 2), 2, false, true, "v1"]]);
    expect(history.state().saving).toBe(false);
    expect(history.state().undoStack).toHaveLength(1);
    expect(notices).toEqual([["canvas_sorted", { n: 9 }, undefined]]);
  });

  it("undo pressed while the block is planned takes the sort: twice takes the step before too, and a full history changes nothing", async () => {
    for (const [steps, presses, left] of [[1, 2, 0], [100, 1, 99]]) {
      const { sort, history, calls, f } = setup();
      f.slow = true;
      const undone: number[] = [];
      for (let i = 0; i < steps; i++) history.record({ sheet: "KQKD", cells: [], replay: async () => (undone.push(i), true) });
      const sorted = sort.quick(false);
      const pressed = Array.from({ length: presses }, () => history.undo());
      await sorted;
      await Promise.all(pressed);
      expect(calls.reverts.map(([id]) => id)).toEqual(["rev1"]);
      expect(undone).toEqual(presses === 2 ? [0] : []);
      expect(history.state().undoStack).toHaveLength(left);
    }
  });

  it("undo reverts the sort's revision, redo sorts again and keeps the new revision", async () => {
    const { sort, history, calls } = setup();
    await sort.quick(true);
    expect(calls.sorts[0]).toEqual(["KQKD", rect(0, 0, 9, 2), 1, true, true, "v1"]);
    await history.undo();
    expect(calls.reverts).toEqual([["rev1", "v2"]]);
    await history.redo();
    expect(calls.sorts).toHaveLength(2);
    expect(calls.sorts[1][5]).toBe("v3");
    await history.undo();
    expect(calls.reverts[1][0]).toBe("rev3");
  });

  it("keeps no undo step without a revision, and says the rows are sorted: the file changed", async () => {
    const { sort, history, f, notices } = setup();
    f.revision = false;
    expect(await sort.quick(false)).toBe(true);
    expect(history.state().undoStack).toHaveLength(0);
    expect(notices).toEqual([["canvas_sorted", { n: 9 }, undefined]]);
  });

  it("rows in order: says so, and leaves the steps to undo and to redo as they were", async () => {
    const { sort, history, calls, f, notices } = setup();
    await sort.quick(false);
    await sort.quick(true);
    await history.undo();
    const { undoStack, redoStack } = history.state();
    expect([undoStack.length, redoStack.length]).toEqual([1, 1]);
    const before = [history.baseVersion(), history.cellsMoved()];
    notices.length = 0;
    f.inOrder = true;
    await sort.quick(false);
    expect(calls.sorts).toHaveLength(3);
    expect(notices).toEqual([["canvas_sort_in_order", undefined, undefined]]);
    expect(history.state().undoStack).toBe(undoStack);
    expect(history.state().redoStack).toBe(redoStack);
    expect([history.baseVersion(), history.cellsMoved()]).toEqual(before);
    // Pressed after the sort has ended, undo takes the step before it.
    await new Promise((r) => setTimeout(r, 0));
    await history.undo();
    expect(calls.reverts.map(([id]) => id)).toEqual(["rev2", "rev1"]);
  });

  it("undo pressed while rows in order are sorted takes no earlier step", async () => {
    const { sort, history, calls, f } = setup();
    await sort.quick(false);
    f.inOrder = f.slow = true;
    const sorted = sort.quick(false);
    const undone = history.undo();
    await sorted;
    await undone;
    expect(calls.reverts).toEqual([]);
    expect(history.state().undoStack).toHaveLength(1);
  });

  it("a failed or empty plan says there is nothing to sort; no file means no plan and no notice", async () => {
    const { sort, history, calls, f, g, notices } = setup();
    f.planFails = true;
    expect(await sort.quick(false)).toBe(false);
    expect(history.state().saving).toBe(false);
    f.planFails = false;
    f.plan = null;
    expect(await sort.quick(false)).toBe(false);
    expect(notices).toEqual([
      ["canvas_sort_nothing", undefined, true],
      ["canvas_sort_nothing", undefined, true],
    ]);
    g.hasFile = false;
    expect(await sort.plan()).toBeNull();
    g.hasFile = true;
    g.sheet = undefined;
    expect(await sort.plan()).toBeNull();
    expect(notices).toHaveLength(2);
    expect(calls.sorts).toHaveLength(0);
  });

  it("a refused range shows its reason as a warning, instead of the failure notice", async () => {
    const { sort, history, f, notices, historyNotices } = setup();
    f.refuse = { kind: "invalid", message: "sort refused [merged]: A1:B2" };
    expect(await sort.quick(false)).toBe(false);
    expect(notices).toEqual([["canvas_sort_refused_merged", undefined, true]]);
    expect(historyNotices).toEqual([]);
    expect(history.state().undoStack).toHaveLength(0);
    expect(sort.refused("bad formula")).toBe(false);
    expect(notices).toHaveLength(1);
  });

  it("read-only or a write saving says the grid is busy; an open editor just does nothing", async () => {
    const { sort, history, calls, g, notices } = setup();
    g.readOnly = true;
    expect(await sort.quick(false)).toBe(false);
    expect(await sort.run({ range: rect(0, 0, 3, 1), keyCol: 0, descending: false, header: false })).toBe(false);
    expect(notices).toEqual([
      ["canvas_edit_busy_notice", undefined, undefined],
      ["canvas_edit_busy_notice", undefined, undefined],
    ]);
    g.readOnly = false;
    g.editing = true;
    expect(await sort.quick(false)).toBe(false);
    await sort.custom();
    g.editing = false;
    history.setSaving(true);
    expect(await sort.quick(false)).toBe(false);
    history.setSaving(false);
    expect(notices.splice(2)).toEqual([["canvas_edit_busy_notice", undefined, undefined]]);
    expect(calls.plans).toHaveLength(0);
    expect(sort.state().dialog).toBeNull();
  });

  it("“Sort…” opens on the planned block; OK sorts with the choices and closes, Cancel writes nothing", async () => {
    const { sort, calls, g, states } = setup();
    g.active = { row: 4, col: 1 };
    await sort.custom();
    expect(sort.state().dialog).toEqual({ range: rect(0, 0, 9, 2), keyCol: 1, descending: false, header: true, headers: ["Name", "Qty", "Price"], maxKeys: 1 });
    expect(states).toHaveLength(1);
    await sort.confirm({ keyCol: 2, descending: true, header: false });
    expect(sort.state().dialog).toBeNull();
    expect(calls.sorts).toEqual([["KQKD", rect(0, 0, 9, 2), 2, true, false, "v1"]]);

    await sort.custom();
    sort.cancel();
    expect(sort.state().dialog).toBeNull();
    await sort.confirm({ keyCol: 0, descending: false, header: true });
    expect(calls.sorts).toHaveLength(1);
  });

  it("several columns are one write and one step to undo, where the host sorts by them", async () => {
    const { sort, calls, history, notices } = setup();
    const then = [{ col: 0, descending: false }];
    await sort.custom();
    await sort.confirm({ keyCol: 2, descending: true, then, header: true });
    expect(calls.sorts).toEqual([]);

    const sent: unknown[] = [];
    const several = setup();
    several.transport.sortLevels = async (sheet, range, keys, header, base) => {
      sent.push([sheet, range, keys, header, base]);
      return { fileVersion: "v9", revisionId: "rev9", recalculated: 0 };
    };
    await several.sort.custom();
    expect(several.sort.state().dialog?.maxKeys).toBe(3);
    await several.sort.confirm({ keyCol: 2, descending: true, then, header: true });
    const keys = [{ col: 2, descending: true }, { col: 0, descending: false }];
    expect(sent).toEqual([["KQKD", rect(0, 0, 9, 2), keys, true, "v1"]]);
    expect(several.calls.sorts).toEqual([]);
    expect(several.history.state().undoStack).toHaveLength(1);
    await several.history.undo();
    expect(several.calls.reverts).toEqual([["rev9", "v9"]]);
    await several.history.redo();
    expect(sent).toHaveLength(2);
    expect(history.state().undoStack).toHaveLength(0);
    expect(notices).toEqual([]);
  });

  it("goes by a colour where the host sorts by levels, and asks for the colours of the dialog's block", async () => {
    const { sort, calls, transport } = setup();
    await sort.custom();
    expect(await sort.colors(2, true)).toBeNull();
    const color = { cell: true, color: "FFC000" };
    await sort.confirm({ keyCol: 2, descending: false, color, header: true });
    expect(calls.sorts).toEqual([]);

    const sent: unknown[] = [];
    transport.sortLevels = async (sheet, range, keys, header, base) => {
      sent.push([sheet, range, keys, header, base]);
      return { fileVersion: "v9", revisionId: "rev9", recalculated: 0 };
    };
    transport.readSortColors = async (sheet, range, header, col) => {
      if (col === 0) throw new Error("gone");
      sent.push([sheet, range, header, col]);
      return { fills: ["FFC000", "none"], inks: [] };
    };
    expect(await sort.colors(2, true)).toBeNull();
    await sort.custom();
    expect(sort.state().dialog?.maxKeys).toBe(64);
    expect(await sort.colors(2, true)).toEqual({ fills: ["FFC000", "none"], inks: [] });
    expect(await sort.colors(0, true)).toBeNull();
    await sort.confirm({ keyCol: 2, descending: false, color, header: true });
    expect(sent).toEqual([
      ["KQKD", rect(0, 0, 9, 2), true, 2],
      ["KQKD", rect(0, 0, 9, 2), [{ col: 2, descending: false, color }], true, "v1"],
    ]);
    expect(calls.sorts).toEqual([]);
  });

  it("the menu has A→Z, Z→A and Sort…, greyed out while a write saves; none when not editable", async () => {
    const { sort, history, calls, g } = setup();
    const m = sort.menu();
    expect(m.map((e) => [e.id, e.labelKey, e.icon, e.disabled])).toEqual([
      ["sort-asc", "canvas_sort_asc", "mdi:sort-alphabetical-ascending", false],
      ["sort-desc", "canvas_sort_desc", "mdi:sort-alphabetical-descending", false],
      ["sort-custom", "canvas_sort_custom", "mdi:sort", false],
    ]);
    m[1].run();
    await new Promise((r) => setTimeout(r, 0));
    await new Promise((r) => setTimeout(r, 0));
    expect(calls.sorts[0][3]).toBe(true);
    history.setSaving(true);
    expect(sort.menu().every((e) => e.disabled)).toBe(true);
    history.setSaving(false);
    g.editable = false;
    expect(sort.menu()).toEqual([]);
  });
});
