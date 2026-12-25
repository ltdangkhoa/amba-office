// The pivot field panel over a real edit history and a host that checks the version of each write:
// a change made while another write saves waits for it and is never answered with a conflict; the
// session's own writes are no change from outside, however late the grid hears of their versions; an
// arrangement held back survives someone else's change and is offered again on the pivot as it is now.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createEditHistory } from "./editHistory.js";
import type { PivotEditInput, PivotPanel } from "./editTransport.js";
import { addTo, setAgg } from "./pivotFieldModel.js";
import { createPivotFields, PIVOT_FIELDS_DEBOUNCE_MS } from "./pivotFields.js";

const field = (name: string, kind = "text") => ({ name, kind });
const PANEL = {
  sheet: "Pivot",
  name: "PT",
  location: "A3:B7",
  fields: [field("Region"), field("Shop"), field("Amount", "number")],
  rows: [{ field: "Region", group: null }],
  cols: [],
  values: [{ field: "Amount", agg: "sum", name: "Sum of Amount", format: null }],
  filters: [],
  layout: "compact",
  totals: true,
  notice: null,
} as unknown as PivotPanel;

function setup(late = false) {
  const file = { version: "v0", n: 0, panel: PANEL, edits: [] as PivotEditInput[], reverted: [] as string[] };
  const host = { busy: false };
  let shown = "v0";
  const reports: string[] = [];
  const said: string[] = [];
  /** The grid has read version `v`. */
  const hear = (v: string) => {
    const was = shown;
    shown = v;
    history.fileVersionChanged(v, was);
  };
  const landed = (base: string) => {
    if (base !== file.version) throw { kind: "conflict", message: "changed" };
    file.version = `v${++file.n}`;
    if (late) reports.push(file.version);
    return { fileVersion: file.version, revisionId: `r${file.n}`, recalculated: 0 };
  };
  const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
  const history = createEditHistory({
    transport: {} as never,
    fileVersion: () => shown,
    sheetName: () => "Pivot",
    reload: () => void (late || setTimeout(() => hear(file.version), 40)),
    notify: (k) => void said.push(k),
  });
  const core = createPivotFields({
    transport: {
      pivotPanel: async () => ({ fileVersion: file.version, panel: file.panel }),
      editPivot: async (input, base) => {
        if (host.busy) throw { kind: "busy", message: "" };
        await wait(100);
        const res = landed(base);
        file.edits.push(input);
        file.panel = { ...file.panel, totals: input.totals, rows: input.rows.map((r) => ({ field: r as string, group: null })), values: input.values as never };
        return res;
      },
      revertOwnerEdit: async (id, base) => (file.reverted.push(id), landed(base)),
    },
    writer: history,
    hasFile: () => true,
    fileMark: () => String(history.outsideChanges()),
    saving: () => history.state().saving,
    editable: () => true,
    readOnly: () => history.readOnly(),
    pivotAt: () => null,
    notify: (k) => void said.push(k),
  });
  return {
    file,
    host,
    said,
    core,
    history,
    /** Another command's write, which takes `ms`. */
    other: (ms: number) =>
      history.send(async (base) => (await wait(ms), landed(base))).then((r) => r && history.record({ sheet: "Pivot", cells: [], replay: async () => (file.reverted.push("other"), true) })),
    /** Someone else writes the file; the grid hears of it (`false`: not yet). */
    outside: (panel: Partial<PivotPanel> = {}, heard = true) => {
      file.version = `x${++file.n}`;
      file.panel = { ...file.panel, ...panel };
      if (heard) hear(file.version);
    },
    hearNext: () => reports.length && hear(reports.shift()!),
  };
}
const PAUSE = PIVOT_FIELDS_DEBOUNCE_MS;
const run = (ms: number) => vi.advanceTimersByTimeAsync(ms);

describe("the field panel and other writes", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("a change waits for a write that saves: both are written, both can be undone, nothing is said", async () => {
    const t = setup();
    await t.core.open("Pivot", "PT");
    void t.other(1000);
    t.core.change((s) => ({ ...s, totals: false }));
    await run(PAUSE + 50);
    expect(t.file.edits).toEqual([]);
    expect(t.core.state().state?.totals).toBe(false);
    await run(3000);
    expect(t.file.edits.map((e) => e.totals)).toEqual([false]);
    expect(t.said).toEqual([]);
    expect(t.history.state().undoStack).toHaveLength(2);
  });

  it("held changes that are applied while a write saves are written after it", async () => {
    const t = setup();
    await t.core.open("Pivot", "PT");
    t.core.setDeferred(true);
    t.core.change((s) => ({ ...s, totals: false }));
    void t.other(1000);
    void t.core.apply();
    await run(3000);
    expect([t.file.edits.length, t.said, t.history.state().undoStack.length]).toEqual([1, [], 2]);
  });

  it("an undo pressed in the pause, or while the change waits, is the change's own", async () => {
    for (const saving of [false, true]) {
      const t = setup();
      await t.core.open("Pivot", "PT");
      const before = t.other(saving ? 1000 : 1);
      if (!saving) {
        await run(100);
        await before;
      }
      t.core.change((s) => ({ ...s, totals: false }));
      void t.history.undo();
      await run(4000);
      expect(t.file.edits).toHaveLength(1);
      expect(t.file.reverted).toEqual(["r2"]);
      expect(t.history.state().undoStack).toHaveLength(1);
    }
  });

  it("a panel closed in the pause lets a waiting undo go", async () => {
    const t = setup();
    await t.core.open("Pivot", "PT");
    t.core.change((s) => ({ ...s, totals: false }));
    t.core.close();
    void t.other(10);
    await run(100);
    void t.history.undo();
    await run(100);
    expect(t.file.reverted).toEqual(["other"]);
  });

  it.each([false, true])("a quick series of changes is never one from outside (versions heard late: %s)", async (late) => {
    const t = setup(late);
    await t.core.open("Pivot", "PT");
    for (let i = 0; i < 8; i++) {
      t.core.change((s) => (i % 2 ? setAgg(s, 0, i % 4 === 1 ? "max" : "min") : addTo(s, "Shop", { zone: "rows", index: i % 4 === 0 ? 0 : 1 })));
      await run([20, 310, 350, 120, 420, 10, 330, 90][i]);
      if (i % 3 === 0) t.hearNext();
    }
    await run(3000);
    while (t.hearNext()) await run(10);
    t.core.change((s) => ({ ...s, totals: false }));
    await run(1000);
    expect(t.said).toEqual([]);
    expect(t.file.edits.length).toBeGreaterThan(3);
    expect(t.file.edits.at(-1)).toMatchObject({ totals: false, values: [{ agg: "min" }] });
    expect(t.history.state().undoStack).toHaveLength(t.file.edits.length);
  });
});

describe("an arrangement held back while someone else changes the file", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());
  async function arranged() {
    const t = setup();
    await t.core.open("Pivot", "PT");
    t.core.setDeferred(true);
    t.core.change((s) => addTo(s, "Shop", { zone: "rows", index: 1 }));
    t.core.change((s) => setAgg(s, 0, "max"));
    return t;
  }
  const rows = (t: ReturnType<typeof setup>) => t.core.state().state?.rows.map((r) => r.field);

  // The grid knows of the change, or the host is the first to refuse.
  it.each([true, false])("is refused once, stays, and the next update writes it (heard before: %s)", async (heard) => {
    const t = await arranged();
    t.outside({ location: "D3:E7" }, heard);
    void t.core.apply();
    await run(1500);
    expect(t.said).toEqual(["canvas_edit_conflict"]);
    expect(t.file.edits).toEqual([]);
    expect(t.core.state()).toMatchObject({ deferred: true, busy: false, saved: { location: "D3:E7" } });
    expect(rows(t)).toEqual(["Region", "Shop"]);
    void t.core.apply();
    await run(1500);
    expect(t.said).toEqual(["canvas_edit_conflict"]);
    expect(t.file.edits).toMatchObject([{ rows: ["Region", "Shop"], values: [{ agg: "max" }] }]);
  });

  it("leaves out the fields that are gone", async () => {
    const t = await arranged();
    t.outside({ fields: [field("Shop"), field("Amount", "number")] as never, rows: [] });
    await t.core.apply();
    expect(rows(t)).toEqual(["Shop"]);
    expect(t.core.state().state?.values).toMatchObject([{ field: "Amount", agg: "max" }]);
  });

  it("stays as well when holding is turned off, and is held again", async () => {
    const t = await arranged();
    t.outside();
    t.core.setDeferred(false);
    await run(1000);
    expect([t.core.state().deferred, rows(t), t.file.edits]).toEqual([true, ["Region", "Shop"], []]);
  });

  it("a change that was not held goes back to the pivot as it is now", async () => {
    const t = setup();
    await t.core.open("Pivot", "PT");
    t.core.change((s) => setAgg(s, 0, "max"));
    t.outside({ totals: false }, false);
    await run(2000);
    expect(t.said).toEqual(["canvas_edit_conflict"]);
    expect(t.core.state()).toMatchObject({ deferred: false, busy: false, state: { totals: false, values: [{ agg: "sum" }] } });
  });

  it("stays while the file is read-only for now, or the host says it is busy", async () => {
    const t = await arranged();
    t.host.busy = true;
    await t.core.apply();
    await t.core.apply();
    expect(t.said).toEqual(["canvas_edit_busy_notice", "canvas_edit_busy_notice"]);
    expect(rows(t)).toEqual(["Region", "Shop"]);
    t.host.busy = false;
    await run(5000);
    void t.core.apply();
    await run(500);
    expect(t.file.edits).toMatchObject([{ rows: ["Region", "Shop"] }]);
  });

  it("stays when an earlier step is undone, and is written after it", async () => {
    const t = setup();
    await t.core.open("Pivot", "PT");
    t.core.change((s) => ({ ...s, totals: false }));
    await run(1000);
    t.core.setDeferred(true);
    t.core.change((s) => addTo(s, "Shop", { zone: "rows", index: 1 }));
    void t.history.undo();
    await run(1000);
    expect([t.file.reverted, rows(t)]).toEqual([["r1"], ["Region", "Shop"]]);
    void t.core.apply();
    await run(1000);
    expect([t.said.filter((k) => k !== "canvas_edit_undone"), t.file.edits.length]).toEqual([[], 2]);
  });

  it("goes when its pivot cannot be changed any more", async () => {
    const t = await arranged();
    t.outside({ notice: "locked" } as never);
    await t.core.apply();
    expect(rows(t)).toEqual(["Region"]);
  });
});
