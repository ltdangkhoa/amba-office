// Hiding and showing rows and columns over a fake file and a real edit history: the entries of a
// selection, what shows hidden ones again, the keys, the write with its undo step, the refusals.
import { describe, expect, it } from "vitest";
import { Axis, type PxRun } from "../grid/axis.js";
import { createEditHistory } from "./editHistory.js";
import { createHideLines, hideLinesKey, hideLinesMenu, showChange, type HideLinesKey, type HideLinesOptions } from "./hideLines.js";
import { SHEET_COLS, SHEET_ROWS } from "./structureEdit.js";

const R = SHEET_ROWS - 1;
const C = SHEET_COLS - 1;
const rows = (first: number, last = first) => ({ firstRow: first, lastRow: last, firstCol: 0, lastCol: C });
const cols = (first: number, last = first) => ({ firstRow: 0, lastRow: R, firstCol: first, lastCol: last });
const ALL = { firstRow: 0, lastRow: R, firstCol: 0, lastCol: C };
const gone = (...spans: [number, number][]): PxRun[] => spans.map(([first, last]) => ({ first, last, size: 0 }));
const geo = (r: PxRun[] = [], c: PxRun[] = []) => ({ rows: new Axis(100, 20, r), cols: new Axis(26, 64, c), lastRow: 9, lastCol: 4 });
const key = (code: string, mods: Partial<HideLinesKey> = {}): HideLinesKey => ({ code, key: code.slice(-1), ctrlKey: true, metaKey: false, shiftKey: false, altKey: false, ...mods });
const tick = () => new Promise((r) => setTimeout(r, 0));

describe("the entries", () => {
  it("hide whole rows or columns, named by their count; cells have none", () => {
    expect(hideLinesMenu(rows(2, 4), geo())).toEqual([
      { id: "hide-lines", labelKey: "canvas_menu_hide", whatKey: "canvas_what_rows", n: 3, icon: "mdi:eye-off-outline", change: { axis: "rows", at: 2, count: 3, hidden: true } },
    ]);
    expect(hideLinesMenu(cols(1), geo())[0]).toMatchObject({ whatKey: "canvas_what_col", n: 1, change: { axis: "cols", at: 1, count: 1, hidden: true } });
    expect(hideLinesMenu({ firstRow: 1, lastRow: 2, firstCol: 1, lastCol: 2 }, geo())).toEqual([]);
    expect(hideLinesMenu(rows(1), null)).toEqual([]);
  });

  it("show hidden ones that are among the selected, and the first ones from the first visible", () => {
    const g = geo(gone([3, 4]), gone([0, 1]));
    expect(hideLinesMenu(rows(2, 5), g)[1]).toEqual({ id: "show-rows", labelKey: "canvas_menu_unhide_rows", icon: "mdi:eye-outline", change: { axis: "rows", at: 2, count: 4, hidden: false } });
    expect(hideLinesMenu(rows(5, 6), g)).toHaveLength(1);
    expect(hideLinesMenu(cols(2), g)[1]).toMatchObject({ id: "show-cols", change: { axis: "cols", at: 0, count: 3, hidden: false } });
    expect(hideLinesMenu(cols(3), g)).toHaveLength(1);
  });

  it("on the whole sheet show both kinds, and do not hide", () => {
    expect(hideLinesMenu(ALL, geo(gone([3, 4]), gone([1, 1]))).map((e) => [e.id, e.disabled ?? false])).toEqual([["hide-lines", true], ["show-rows", false], ["show-cols", false]]);
    expect(hideLinesMenu(ALL, geo()).map((e) => e.id)).toEqual(["hide-lines"]);
  });

  it("find hidden rows past the last drawn one and in a sheet whose rows are hidden by default", () => {
    expect(showChange(rows(200, 300), "rows", geo(gone([3, 4])))).toBeNull();
    const byDefault = { ...geo(), rows: new Axis(100, 0, [{ first: 0, last: 4, size: 20 }]) };
    expect(showChange(rows(4, 6), "rows", byDefault)).toEqual({ axis: "rows", at: 4, count: 3, hidden: false });
    expect(showChange(rows(1, 4), "rows", byDefault)).toBeNull();
  });
});

describe("the keys", () => {
  it("are Ctrl+9 and Ctrl+0, with Shift to show; ⌘0 is the zoom's", () => {
    expect(hideLinesKey(key("Digit9"))).toEqual({ axis: "rows", hidden: true });
    expect(hideLinesKey(key("Digit0"))).toEqual({ axis: "cols", hidden: true });
    expect(hideLinesKey(key("Digit9", { key: "(", shiftKey: true }))).toEqual({ axis: "rows", hidden: false });
    expect(hideLinesKey(key("Digit0", { key: ")", shiftKey: true }))).toEqual({ axis: "cols", hidden: false });
    for (const k of [key("Digit0", { ctrlKey: false, metaKey: true }), key("Digit9", { ctrlKey: false }), key("Digit9", { altKey: true }), key("Digit8"), key("KeyC")]) expect(hideLinesKey(k)).toBeNull();
  });
});

function setup(over: Partial<HideLinesOptions> = {}) {
  let version = 1;
  const calls: unknown[][] = [];
  const write = (...call: unknown[]) => {
    calls.push(call);
    version++;
    return { fileVersion: `v${version}`, revisionId: `r${version - 1}`, recalculated: 0 };
  };
  const transport = {
    writeCells: () => Promise.reject(new Error("not used")),
    hideLines: async (...call: unknown[]) => write(...call),
    revertOwnerEdit: async (id: string, base: string) => write("undo", id, base),
  } as unknown as HideLinesOptions["transport"] & Parameters<typeof createEditHistory>[0]["transport"];
  const history = createEditHistory({ transport, fileVersion: () => "v1", sheetName: () => "Data", reload: () => {}, notify: () => {} });
  const g = { sel: rows(2, 3), geo: geo(), editable: true, readOnly: false, editing: false, mark: "1" };
  const notices: string[] = [];
  const hide = createHideLines({
    transport,
    writer: history,
    geometry: () => g.geo,
    sheetName: () => "Data",
    fileMark: () => g.mark,
    selection: () => g.sel,
    editable: () => g.editable,
    readOnly: () => g.readOnly,
    editing: () => g.editing,
    saving: () => history.state().saving,
    notify: (k) => notices.push(k),
    ...over,
  });
  return { hide, history, calls, g, notices };
}

describe("createHideLines", () => {
  it("writes an entry as one undo step; undo reverts it, redo writes again", async () => {
    const { hide, history, calls } = setup();
    expect(await hide.run(hide.menu()[0].change)).toBe(true);
    await history.undo();
    await history.redo();
    await history.undo();
    expect(calls).toEqual([
      ["Data", "rows", 2, 2, true, "v1"],
      ["undo", "r1", "v2"],
      ["Data", "rows", 2, 2, true, "v3"],
      ["undo", "r3", "v4"],
    ]);
  });

  it("the keys take the rows or columns of any selection, and write nothing where none is hidden", async () => {
    const { hide, calls, g } = setup();
    g.sel = { firstRow: 1, lastRow: 2, firstCol: 3, lastCol: 3 };
    expect(hide.handleKey(key("Digit0"))).toBe(true);
    await tick();
    expect(hide.handleKey(key("Digit9", { shiftKey: true }))).toBe(true);
    await tick();
    expect(hide.handleKey(key("Digit0", { repeat: true }))).toBe(true);
    await tick();
    expect(calls).toEqual([["Data", "cols", 3, 1, true, "v1"]]);
    expect(hide.handleKey(key("KeyC"))).toBe(false);
    g.editable = false;
    expect(hide.handleKey(key("Digit0"))).toBe(false);
    expect(hide.menu()).toEqual([]);
  });

  it("tells that a filter hides the rows", async () => {
    const message = "the rows are hidden by a filter";
    const { hide, history, notices } = setup({ transport: { hideLines: () => Promise.reject({ kind: "invalid", message }), revertOwnerEdit: () => Promise.reject(new Error("not used")) } });
    expect(await hide.run({ axis: "rows", at: 1, count: 2, hidden: false })).toBe(false);
    expect(notices).toEqual(["canvas_unhide_filtered"]);
    expect(history.state().undoStack).toHaveLength(0);
  });

  it("says so when the file is busy or became another one, and never hides all of a sheet", async () => {
    const { hide, calls, g, notices } = setup();
    const at = hide.here();
    const { change } = hide.menu()[0];
    g.mark = "2";
    expect(await hide.run(change, at)).toBe(false);
    g.readOnly = true;
    expect(hide.canEdit()).toBe(false);
    expect(await hide.run(change)).toBe(false);
    g.readOnly = false;
    g.sel = ALL;
    expect(await hide.run(hide.menu()[0].change)).toBe(false);
    expect(notices).toEqual(["canvas_edit_conflict", "canvas_edit_busy_notice"]);
    expect(calls).toEqual([]);
  });
});
