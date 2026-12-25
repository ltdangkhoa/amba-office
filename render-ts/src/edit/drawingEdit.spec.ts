// Drawings as objects on the grid, headless, over a fake file and a real edit history: a press
// selects (or grabs a handle), a drag moves or resizes as one owner edit that undo reverts, a
// click writes nothing, arrows nudge (one write per burst), Delete removes, Esc lets go, and
// nothing is written to a file that cannot be.
import { describe, expect, it } from "vitest";
import { fakeWorkbook } from "../grid/canvasTestKit.testkit.js";
import { SheetGeometry } from "../grid/geometry.js";
import { createDrawingEdit, drawingKeyAction, drawingLabel, isDrawingDrag, DRAWING_NUDGE_MS, type DrawingEditOptions } from "./drawingEdit.js";
import { createEditHistory } from "./editHistory.js";
import type { DrawingPlacement, DrawingTransport } from "./editTransport.js";
import type { DrawingObject } from "./drawingMove.js";

type Obj = DrawingObject & { id: number };

function geometry(): SheetGeometry {
  const l = fakeWorkbook([{ name: "S", cells: [{ row: 0, col: 0, value: "x" }] }]).layout(null);
  return SheetGeometry.fromLayout(l);
}

function obj(anchor: number, row: number, col: number, w = 100, h = 60, kind: string | undefined = "picture", name = `Object ${anchor}`): Obj {
  return { id: anchor + 2, anchor, name, kind, from: { row, col, dx: 0, dy: 0 }, width: w, height: h };
}

const key = (k: string, shiftKey = false) => ({ key: k, shiftKey });
const tick = async (n = 4) => {
  for (let i = 0; i < n; i++) await new Promise((r) => setTimeout(r, 0));
};

describe("drawing rules", () => {
  it("reads the keys: Delete/Backspace remove, arrows nudge 1 px (10 with ⇧), Esc lets go", () => {
    expect(drawingKeyAction(key("Delete"))).toEqual({ kind: "remove" });
    expect(drawingKeyAction(key("Backspace"))).toEqual({ kind: "remove" });
    expect(drawingKeyAction(key("ArrowLeft"))).toEqual({ kind: "nudge", dx: -1, dy: 0 });
    expect(drawingKeyAction(key("ArrowDown", true))).toEqual({ kind: "nudge", dx: 0, dy: 10 });
    expect(drawingKeyAction(key("ArrowUp"))).toEqual({ kind: "nudge", dx: 0, dy: -1 });
    expect(drawingKeyAction(key("ArrowRight", true))).toEqual({ kind: "nudge", dx: 10, dy: 0 });
    expect(drawingKeyAction(key("Escape"))).toEqual({ kind: "release" });
    expect(drawingKeyAction(key("a"))).toBeNull();
  });

  it("a travel under 3 px is a click; the label is the name, else the kind, else object", () => {
    expect(isDrawingDrag(1, 2)).toBe(false);
    expect(isDrawingDrag(3, 0)).toBe(true);
    expect(isDrawingDrag(2, 3)).toBe(true);
    expect(drawingLabel({ name: "Chart 1", kind: "chart" })).toBe("Chart 1");
    expect(drawingLabel({ name: "", kind: "shape" })).toBe("shape");
    expect(drawingLabel({ name: "", kind: undefined })).toBe("object");
  });
});

/** A fake file: every accepted write bumps the version and keeps a revision; timers by hand. */
function setup(over: Partial<DrawingEditOptions<Obj>> = {}, charts: Obj[] = [obj(0, 1, 1)]) {
  const geo = geometry();
  let version = 1;
  const calls = { move: [] as Array<[string, number, DrawingPlacement, string]>, del: [] as Array<[string, number, string]>, reverts: [] as Array<[string, string]> };
  const f = { refuse: null as unknown };
  const write = (): { fileVersion: string; revisionId: string; recalculated: number } => {
    if (f.refuse) {
      const e = f.refuse;
      f.refuse = null;
      throw e;
    }
    version++;
    return { fileVersion: `v${version}`, revisionId: `r${version}`, recalculated: 0 };
  };
  const transport = {
    async writeCells(): Promise<never> {
      throw new Error("not used");
    },
    async moveDrawing(sheet: string, anchor: number, to: DrawingPlacement, base: string) {
      calls.move.push([sheet, anchor, to, base]);
      return write();
    },
    async deleteDrawing(sheet: string, anchor: number, base: string) {
      calls.del.push([sheet, anchor, base]);
      return write();
    },
    async revertOwnerEdit(id: string, base: string) {
      calls.reverts.push([id, base]);
      version++;
      return { fileVersion: `v${version}`, revisionId: `undo${version}` };
    },
  };
  const history = createEditHistory({ transport, fileVersion: () => "v1", sheetName: () => "S", reload: () => {}, notify: () => {} });
  const g = { editable: true, readOnly: false, editing: false, charts };
  const timers: Array<{ fn: () => void; ms: number; done: boolean }> = [];
  const notices: Array<[string, { what: string }]> = [];
  const d = createDrawingEdit<Obj>({
    transport: transport as DrawingTransport,
    writer: history,
    geometry: () => geo,
    view: () => ({ width: 800, height: 600, scrollLeft: 0, scrollTop: 0 }),
    charts: () => g.charts,
    sheetName: () => "S",
    editable: () => g.editable,
    readOnly: () => g.readOnly,
    editing: () => g.editing,
    saving: () => history.state().saving,
    notify: (k, p) => notices.push([k, p]),
    setTimer: (fn, ms) => {
      const t = { fn, ms, done: false };
      timers.push(t);
      return t;
    },
    clearTimer: (t) => ((t as { done: boolean }).done = true),
    ...over,
  });
  const states: unknown[] = [];
  d.onChange((s) => states.push(s));
  const fire = () => {
    for (const t of timers.filter((t) => !t.done)) {
      t.done = true;
      t.fn();
    }
  };
  const x = geo.headerW + geo.cols.offset(1) + 20;
  const y = geo.headerH + geo.rows.offset(1) + 20;
  return { geo, d, history, calls, f, g, notices, states, timers, fire, x, y };
}

describe("createDrawingEdit", () => {
  it("moves the object by two rows as one edit that undo reverts and redo writes again", async () => {
    const { geo, d, history, calls, x, y } = setup();
    expect(d.press(x, y)).toBe(true);
    expect(d.dragging()).toBe(true);
    const down = geo.rows.offset(3) - geo.rows.offset(1);
    d.move({ x, y: y + down });
    expect(d.state().ghost?.from.row).toBe(3);
    d.up();
    expect(d.dragging()).toBe(false);
    await tick();
    expect(history.state().undoStack).toHaveLength(1);
    const [sheet, anchor, to, base] = calls.move[0];
    expect([sheet, anchor, to.from.row, base]).toEqual(["S", 0, 3, "v1"]);
    await history.undo();
    expect(calls.reverts).toEqual([["r2", "v2"]]);
    await history.redo();
    expect(calls.move[1][3]).toBe("v3");
    expect(calls.move[1][2]).toEqual(to);
  });

  it("a click without travel selects and writes nothing", async () => {
    const { d, calls, x, y } = setup();
    d.press(x, y);
    d.move({ x: x + 1, y });
    expect(d.state().ghost).toBeNull();
    d.up();
    await tick();
    expect(d.state().selected?.anchor).toBe(0);
    expect(calls.move).toEqual([]);
  });

  it("a press outside every object selects nothing and starts no drag", () => {
    const { geo, d } = setup();
    expect(d.press(geo.headerW + 2, geo.headerH + 2)).toBe(false);
    expect(d.state().selected).toBeNull();
    expect(d.dragging()).toBe(false);
  });

  it("a press on a handle of the selected object resizes it", async () => {
    const { geo, d, calls, x, y } = setup();
    d.press(x, y);
    d.up();
    const right = geo.headerW + geo.cols.offset(1) + 100;
    const mid = geo.headerH + geo.rows.offset(1) + 30;
    expect(d.press(right, mid)).toBe(true);
    d.move({ x: right + 40, y: mid }, { shift: true });
    expect(d.state().ghost?.width).toBe(140);
    d.up();
    await tick();
    expect(calls.move[0][2]).toMatchObject({ width: 140, height: 60 });
  });

  it("pick selects without starting a drag", () => {
    const { d, x, y } = setup();
    expect(d.pick(x, y)).toBe(true);
    expect(d.dragging()).toBe(false);
    expect(d.state().selected?.anchor).toBe(0);
  });

  it("a drag, a nudge and a delete while a write saves are said once each, and write nothing", async () => {
    const { d, history, calls, notices: notes, x, y } = setup();
    history.setSaving(true);
    d.press(x, y);
    d.up();
    expect(notes).toEqual([]); // the press selects
    d.press(x, y);
    d.move({ x: x + 40, y });
    d.move({ x: x + 60, y });
    d.up();
    expect(notes.splice(0).map((n) => n[0])).toEqual(["canvas_edit_busy_notice"]);
    d.handleKey(key("ArrowLeft"));
    d.handleKey({ ...key("ArrowLeft"), repeat: true });
    d.handleKey(key("Delete"));
    await tick();
    expect(notes.map((n) => n[0])).toEqual(["canvas_edit_busy_notice", "canvas_edit_busy_notice"]);
    expect([calls.move, calls.del]).toEqual([[], []]);
  });

  it("selects but never drags an object without an anchor, or on a file it cannot write", () => {
    const noAnchor = setup({}, [obj(-1, 1, 1)]);
    expect(noAnchor.d.press(noAnchor.x, noAnchor.y)).toBe(true);
    expect(noAnchor.d.dragging()).toBe(false);
    noAnchor.d.nudgeBy(1, 0);
    expect(noAnchor.d.state().ghost).toBeNull();
    const ro = setup();
    ro.g.readOnly = true;
    expect(ro.d.press(ro.x, ro.y)).toBe(true);
    expect(ro.d.dragging()).toBe(false);
    expect(ro.d.canEdit()).toBe(false);
  });

  it("arrows nudge the selected object; a burst is one write when the timer fires", async () => {
    const { d, calls, history, fire, timers, x, y, geo } = setup();
    d.pick(x, y);
    expect(d.handleKey(key("ArrowRight"))).toBe(true);
    expect(d.handleKey(key("ArrowRight", true))).toBe(true);
    expect(d.handleKey(key("ArrowDown"))).toBe(true);
    expect(timers.map((t) => t.ms)).toEqual([DRAWING_NUDGE_MS, DRAWING_NUDGE_MS, DRAWING_NUDGE_MS]);
    expect(timers.filter((t) => !t.done)).toHaveLength(1);
    expect(d.state().ghost?.from).toEqual({ row: 1, col: 1, dx: 11, dy: 1 });
    expect(calls.move).toEqual([]);
    fire();
    await tick();
    expect(calls.move).toHaveLength(1);
    expect(calls.move[0][2]).toMatchObject({ x: geo.cols.offset(1) + 11, y: geo.rows.offset(1) + 1, width: 100, height: 60 });
    expect(history.state().undoStack).toHaveLength(1);
  });

  it("Delete right after the arrows: that object's move is dropped, another object's is written first", async () => {
    const two = [obj(0, 1, 1, 100, 60, "chart", ""), obj(1, 12, 1, 100, 60, "chart", "")];
    const own = setup({}, two);
    own.d.pick(own.x, own.y);
    own.d.nudgeBy(5, 0);
    await own.d.remove();
    own.fire();
    await tick();
    expect([own.calls.move.length, own.calls.del.map((c) => c[1])]).toEqual([0, [0]]);
    const t = setup({}, two);
    t.d.pick(t.x, t.y);
    t.d.nudgeBy(5, 0);
    t.d.pick(t.x, t.geo.headerH + t.geo.rows.offset(12) + 20);
    expect(t.d.state().selected?.anchor).toBe(1);
    await t.d.remove();
    t.fire();
    await tick();
    expect([t.calls.move.map((c) => c[1]), t.calls.del.map((c) => [c[1], c[2]])]).toEqual([[0], [[1, "v2"]]]);
  });

  it("undo right after an arrow key takes that move, not the step before; a dropped move leaves it", async () => {
    const setupWith = () => {
      const t = setup({}, [obj(0, 1, 1)]);
      const undone: string[] = [];
      t.history.record({ sheet: "S", cells: [], replay: async () => (undone.push("before"), true) });
      t.d.pick(t.x, t.y);
      t.d.nudgeBy(1, 0);
      t.d.nudgeBy(1, 0);
      const pressed = t.history.undo();
      return { ...t, undone, pressed };
    };
    const t = setupWith();
    await tick();
    expect([t.undone, t.calls.reverts]).toEqual([[], []]);
    t.fire();
    await t.pressed;
    expect([t.undone, t.calls.move.length, t.calls.reverts]).toEqual([[], 1, [["r2", "v2"]]]);
    // The grid goes away before the pause is over: nothing is written, nothing is undone.
    const gone = setupWith();
    gone.d.dispose();
    await gone.pressed;
    expect([gone.undone, gone.calls.move]).toEqual([[], []]);
    // The move is refused: the undo was meant for it.
    const refused = setupWith();
    refused.f.refuse = { kind: "failed", message: "disk" };
    refused.fire();
    await refused.pressed;
    expect(refused.undone).toEqual([]);
    await refused.history.undo();
    expect(refused.undone).toEqual(["before"]);
  });

  it("arrows on a second object write the first one's move, not drop it", async () => {
    const t = setup({}, [obj(0, 1, 1, 100, 60, "chart", ""), obj(1, 12, 1, 100, 60, "chart", "")]);
    t.d.pick(t.x, t.y);
    t.d.nudgeBy(5, 0);
    t.d.pick(t.x, t.geo.headerH + t.geo.rows.offset(12) + 20);
    t.d.nudgeBy(5, 0);
    await tick();
    t.fire();
    await tick();
    expect(t.calls.move.map((c) => c[1])).toEqual([0, 1]);
  });

  it("Delete removes the selected object as one edit, says so, and undo restores it", async () => {
    const { d, calls, history, notices, x, y } = setup({}, [obj(0, 1, 1, 100, 60, "chart", "")]);
    d.pick(x, y);
    expect(d.handleKey(key("Delete"))).toBe(true);
    await tick();
    expect(calls.del).toEqual([["S", 0, "v1"]]);
    expect(d.state().selected).toBeNull();
    expect(notices).toEqual([["canvas_deleted", { what: "chart" }]]);
    await history.undo();
    expect(calls.reverts).toEqual([["r2", "v2"]]);
  });

  it("a refused delete keeps the selection and says nothing", async () => {
    const { d, f, calls, notices, x, y } = setup();
    d.pick(x, y);
    f.refuse = { kind: "invalid", message: "no drawing" };
    expect(await d.remove()).toBe(false);
    expect(calls.del).toHaveLength(1);
    expect(d.state().selected?.anchor).toBe(0);
    expect(notices).toEqual([]);
  });

  it("a refused move drops the ghost", async () => {
    const { geo, d, f, x, y } = setup();
    d.press(x, y);
    d.move({ x: x + 30, y });
    expect(d.state().ghost).not.toBeNull();
    f.refuse = { kind: "failed", message: "disk" };
    const ok = await d.place(d.state().selected!, { left: geo.cols.offset(2), top: 0, width: 100, height: 60 });
    expect(ok).toBe(false);
    expect(d.state().ghost).toBeNull();
  });

  it("Escape lets the object go; keys without a selection are not handled", () => {
    const { d, x, y } = setup();
    expect(d.handleKey(key("Delete"))).toBe(false);
    d.pick(x, y);
    expect(d.handleKey(key("a"))).toBe(false);
    expect(d.handleKey(key("Escape"))).toBe(true);
    expect(d.state()).toEqual({ selected: null, ghost: null });
  });

  it("nothing is written while read-only, an editor is open or not editable", async () => {
    const { d, g, calls, x, y } = setup();
    d.pick(x, y);
    g.editing = true;
    expect(await d.remove()).toBe(false);
    g.editing = false;
    g.editable = false;
    d.nudgeBy(1, 1);
    expect(d.state().ghost).toBeNull();
    expect(await d.place(d.state().selected!, { left: 0, top: 0, width: 10, height: 10 })).toBe(false);
    expect(calls.move).toEqual([]);
    expect(calls.del).toEqual([]);
  });

  it("announces only changes; clear drops the selection; dispose stops a pending nudge", () => {
    const { d, states, timers, x, y } = setup();
    d.pick(x, y);
    const n = states.length;
    d.clear();
    d.clear();
    expect(states.length).toBe(n + 1);
    d.pick(x, y);
    d.nudgeBy(0, 1);
    d.dispose();
    expect(timers.every((t) => t.done)).toBe(true);
  });
});
