// Freeze panes, headless, over a fake file and a real edit history: the entries and their splits,
// the view-only choices, the write with its undo step, and a file that cannot be written
// (read-only, a CSV, a busy refusal) freezing the view only.
import { describe, expect, it } from "vitest";
import { createEditHistory } from "./editHistory.js";
import type { FreezeTransport } from "./editTransport.js";
import { createFreezePanes, createFrozenView, freezeMenu, freezeSplitOf, shownFreeze, viewOnlyFreeze, type FreezePanesOptions, type FrozenSplit } from "./freezePanes.js";

describe("freeze rules", () => {
  it("splits above and left of the active cell, the top row, the first column, none", () => {
    const a = { row: 2, col: 3 };
    expect(freezeSplitOf("at", a)).toEqual({ rows: 2, cols: 3 });
    expect(freezeSplitOf("row", a)).toEqual({ rows: 1, cols: 0 });
    expect(freezeSplitOf("col", a)).toEqual({ rows: 0, cols: 1 });
    expect(freezeSplitOf("none", a)).toEqual({ rows: 0, cols: 0 });
  });

  it("offers the three freezes, unfreeze only while a freeze is shown, and no freeze-at on A1", () => {
    const m = freezeMenu({ row: 2, col: 2 }, null);
    expect(m.map((e) => e.id)).toEqual(["freeze-at", "freeze-row", "freeze-col"]);
    expect(m.map((e) => e.labelKey)).toEqual(["canvas_freeze_at", "canvas_freeze_row", "canvas_freeze_col"]);
    expect(m.map((e) => e.icon)).toEqual(["mdi:snowflake", "mdi:table-row", "mdi:table-column"]);
    expect(m[0].disabled).toBe(false);
    // Only "freeze at" carries a disabled flag.
    expect(m.slice(1).every((e) => !("disabled" in e))).toBe(true);
    const frozen = freezeMenu({ row: 0, col: 0 }, { rows: 1, cols: 0 });
    expect(frozen.map((e) => e.id)).toEqual(["freeze-at", "freeze-row", "freeze-col", "unfreeze"]);
    expect(frozen[0].disabled).toBe(true);
    expect(frozen[3]).toMatchObject({ labelKey: "canvas_unfreeze", icon: "mdi:snowflake-off", action: "none" });
    // A cell in row 1 or column A still freezes (only rows, or only columns).
    expect(freezeMenu({ row: 0, col: 2 }, null)[0].disabled).toBe(false);
  });

  it("the view-only choice wins over the file's; null is an unfrozen view", () => {
    const file: FrozenSplit = { rows: 1, cols: 1 };
    expect(shownFreeze(undefined, file)).toBe(file);
    expect(shownFreeze(null, file)).toBeNull();
    expect(shownFreeze({ rows: 2, cols: 0 }, null)).toEqual({ rows: 2, cols: 0 });
    expect(viewOnlyFreeze({ S: null }, "S")).toBeNull();
    expect(viewOnlyFreeze({ S: null }, "T")).toBeUndefined();
    expect(viewOnlyFreeze({ S: null }, undefined)).toBeUndefined();
    // Not an inherited property.
    expect(viewOnlyFreeze({}, "toString")).toBeUndefined();
  });
});

describe("createFrozenView", () => {
  it("keeps a choice per sheet, drops one, forgets all, and announces each change", () => {
    let sheet: string | undefined = "S";
    const v = createFrozenView(() => sheet);
    const seen: unknown[] = [];
    const off = v.onChange((s) => seen.push(s));
    expect(v.frozenView()).toBeUndefined();
    v.set("S", { rows: 2, cols: 1 });
    v.set("T", null);
    expect(v.frozenView()).toEqual({ rows: 2, cols: 1 });
    sheet = "T";
    expect(v.frozenView()).toBeNull();
    const before = v.state();
    v.drop("T");
    expect(v.frozenView()).toBeUndefined();
    expect(before).toEqual({ S: { rows: 2, cols: 1 }, T: null });
    expect(v.state()).not.toBe(before);
    v.forget();
    sheet = "S";
    expect(v.frozenView()).toBeUndefined();
    expect(seen).toHaveLength(4);
    off();
    v.set("S", null);
    expect(seen).toHaveLength(4);
    sheet = undefined;
    expect(v.frozenView()).toBeUndefined();
  });
});

/** A fake file: every accepted write bumps the version and keeps a revision. */
function setup(over: Partial<FreezePanesOptions> = {}) {
  let version = 1;
  const calls = { freeze: [] as Array<[string, number, number, string]>, reverts: [] as Array<[string, string]> };
  const f = { refuse: null as unknown, revision: true, frozen: null as FrozenSplit | null };
  const transport = {
    async writeCells(): Promise<never> {
      throw new Error("not used");
    },
    async freeze(sheet: string, rows: number, cols: number, base: string) {
      calls.freeze.push([sheet, rows, cols, base]);
      if (f.refuse) {
        const e = f.refuse;
        f.refuse = null;
        throw e;
      }
      f.frozen = rows || cols ? { rows, cols } : null;
      version++;
      return { fileVersion: `v${version}`, revisionId: f.revision ? `rev${version}` : null, recalculated: 0 };
    },
    async revertOwnerEdit(id: string, base: string) {
      calls.reverts.push([id, base]);
      version++;
      return { fileVersion: `v${version}`, revisionId: `undo${version}` };
    },
  };
  const historyNotices: string[] = [];
  const history = createEditHistory({ transport, fileVersion: () => "v1", sheetName: () => "Lưới", reload: () => {}, notify: (k) => historyNotices.push(k) });
  const g = { active: { row: 2, col: 2 }, editable: true, readOnly: false, editing: false, sheet: "Lưới" as string | undefined };
  const view = createFrozenView(() => g.sheet);
  const notices: Array<[string, boolean]> = [];
  const freeze = createFreezePanes({
    transport: transport as FreezeTransport,
    writer: history,
    view,
    sheetName: () => g.sheet,
    active: () => g.active,
    fileFrozen: () => f.frozen,
    editable: () => g.editable,
    readOnly: () => g.readOnly || history.readOnly(),
    editing: () => g.editing,
    saving: () => history.state().saving,
    notify: (k, warn) => notices.push([k, warn]),
    ...over,
  });
  return { freeze, history, view, calls, f, g, notices, historyNotices };
}

describe("createFreezePanes", () => {
  it("freeze at C3 writes rows 2 and columns 2 as one owner edit; unfreeze writes 0, 0", async () => {
    const { freeze, calls, f, notices } = setup();
    expect(freeze.menu().map((e) => e.id)).not.toContain("unfreeze");
    expect(await freeze.run(freeze.menu()[0].action)).toBe(true);
    expect(calls.freeze[0]).toEqual(["Lưới", 2, 2, "v1"]);
    expect(freeze.current()).toEqual({ rows: 2, cols: 2 });
    // With a freeze the menu offers to remove it.
    const entry = freeze.menu().find((e) => e.id === "unfreeze")!;
    expect(await freeze.run(entry.action)).toBe(true);
    expect(calls.freeze[1]).toEqual(["Lưới", 0, 0, "v2"]);
    expect(f.frozen).toBeNull();
    expect(notices).toEqual([]);
  });

  it("the first row and the first column freeze only that", async () => {
    const { freeze, calls } = setup();
    await freeze.freezeFirstRow();
    expect(calls.freeze.at(-1)).toEqual(["Lưới", 1, 0, "v1"]);
    await freeze.freezeFirstCol();
    expect(calls.freeze.at(-1)).toEqual(["Lưới", 0, 1, "v2"]);
    await freeze.freezeAtActive();
    expect(calls.freeze.at(-1)).toEqual(["Lưới", 2, 2, "v3"]);
    await freeze.unfreeze();
    expect(calls.freeze.at(-1)).toEqual(["Lưới", 0, 0, "v4"]);
  });

  it("undo reverts the freeze's revision, redo freezes again with its own revision", async () => {
    const { freeze, history, calls } = setup();
    await freeze.apply(3, 0);
    expect(history.state().undoStack).toHaveLength(1);
    await history.undo();
    expect(calls.reverts).toEqual([["rev2", "v2"]]);
    await history.redo();
    expect(calls.freeze[1]).toEqual(["Lưới", 3, 0, "v3"]);
    await history.undo();
    expect(calls.reverts[1]).toEqual(["rev4", "v4"]);
  });

  it("a write without a revision keeps no undo step", async () => {
    const { freeze, history, f } = setup();
    f.revision = false;
    expect(await freeze.apply(1, 0)).toBe(true);
    expect(history.state().undoStack).toHaveLength(0);
  });

  it("a written freeze drops the sheet's view-only choice", async () => {
    const { freeze, view } = setup();
    view.set("Lưới", { rows: 5, cols: 5 });
    expect(freeze.current()).toEqual({ rows: 5, cols: 5 });
    await freeze.apply(1, 1);
    expect(view.frozenView()).toBeUndefined();
    expect(freeze.current()).toEqual({ rows: 1, cols: 1 });
  });

  it("a read-only file freezes the view only, says so, and writes nothing", async () => {
    const { freeze, view, calls, g, notices } = setup();
    g.readOnly = true;
    g.active = { row: 2, col: 1 };
    expect(await freeze.freezeAtActive()).toBe(true);
    expect(calls.freeze).toEqual([]);
    expect(view.frozenView()).toEqual({ rows: 2, cols: 1 });
    expect(freeze.current()).toEqual({ rows: 2, cols: 1 });
    expect(notices).toEqual([["canvas_freeze_view_only", true]]);
    // Unfreezing a view-only freeze keeps the view unfrozen, over the file's freeze.
    expect(freeze.menu().map((e) => e.id)).toContain("unfreeze");
    await freeze.unfreeze();
    expect(view.frozenView()).toBeNull();
    expect(freeze.current()).toBeNull();
  });

  it("a file the grid cannot write at all (a CSV) freezes the view only", async () => {
    const { freeze, calls, g, notices } = setup();
    g.editable = false;
    await freeze.freezeFirstRow();
    expect(calls.freeze).toEqual([]);
    expect(freeze.current()).toEqual({ rows: 1, cols: 0 });
    expect(notices).toHaveLength(1);
  });

  it("a busy refusal turns read-only: the freeze stays in the view", async () => {
    const { freeze, calls, f, notices, historyNotices } = setup();
    f.refuse = { kind: "busy", message: "an agent is writing" };
    expect(await freeze.freezeFirstCol()).toBe(true);
    expect(calls.freeze).toHaveLength(1);
    expect(f.frozen).toBeNull();
    expect(freeze.current()).toEqual({ rows: 0, cols: 1 });
    expect(historyNotices).toContain("canvas_edit_busy_notice");
    expect(notices).toEqual([["canvas_freeze_view_only", true]]);
  });

  it("another refusal changes nothing and returns false", async () => {
    const { freeze, view, f, notices } = setup();
    f.refuse = { kind: "invalid", message: "no such sheet" };
    expect(await freeze.freezeFirstRow()).toBe(false);
    expect(view.frozenView()).toBeUndefined();
    expect(notices).toEqual([]);
  });

  it("does nothing with no sheet, an editor open or a write in flight", async () => {
    const { freeze, calls, g, notices } = setup();
    g.sheet = undefined;
    expect(await freeze.freezeFirstRow()).toBe(false);
    g.sheet = "Lưới";
    g.editing = true;
    expect(await freeze.freezeFirstRow()).toBe(false);
    g.editing = false;
    const busy = setup({ saving: () => true });
    expect(await busy.freeze.freezeFirstRow()).toBe(false);
    expect(calls.freeze).toEqual([]);
    expect(busy.calls.freeze).toEqual([]);
    expect(notices).toEqual([]);
  });

  it("current() is the file's freeze until a view-only choice is made", () => {
    const { freeze, f, view } = setup();
    f.frozen = { rows: 1, cols: 0 };
    expect(freeze.current()).toEqual({ rows: 1, cols: 0 });
    view.set("Lưới", null);
    expect(freeze.current()).toBeNull();
  });
});
