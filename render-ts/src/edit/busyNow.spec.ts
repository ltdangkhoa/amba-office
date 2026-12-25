// An edit chosen while the file is being written is not taken: the user is told, once for each
// action, and nothing is written. A held key says so once.
import { describe, expect, it } from "vitest";
import { Axis } from "../grid/axis.js";
import { SheetGeometry } from "../grid/geometry.js";
import { createAutoFilter } from "./autoFilter.js";
import { createCellActions } from "./cellActions.js";
import { createCellFormat } from "./cellFormat.js";
import { createChartEdit } from "./chartEdit.js";
import { createFillHandle } from "./fillHandle.js";
import { createFreezePanes } from "./freezePanes.js";
import { createPasteFlow } from "./pasteFlow.js";
import { createPivotCreate } from "./pivotCreate.js";
import { createPivotRefresh } from "./pivotRefresh.js";
import { createCellReplace } from "./replaceCells.js";
import { createSheetTabs } from "./sheetTabs.js";
import { createSortRange } from "./sortRange.js";
import { createStructureEdit } from "./structureEdit.js";

const rect = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol) => ({ firstRow, firstCol, lastRow, lastCol });
const settle = async () => {
  for (let i = 0; i < 4; i++) await new Promise((r) => setTimeout(r, 0));
};

function setup() {
  const flags = { saving: true, editing: false };
  const wrote: string[] = [];
  const said: string[] = [];
  const transport = new Proxy({}, { get: (_t, name: string) => async () => void wrote.push(name) });
  const base = {
    transport,
    writer: { send: async () => void wrote.push("send"), record() {} },
    sheetName: () => "Data",
    selection: () => rect(2, 1, 3, 2),
    active: () => ({ row: 2, col: 1 }),
    geometry: () => new SheetGeometry({ rows: new Axis(40, 20), cols: new Axis(10, 64), headerW: 40, headerH: 20, lastRow: 9, lastCol: 4 }),
    view: { width: 700, height: 500, scrollLeft: 0, scrollTop: 0 },
    hasFile: () => true,
    fileName: () => "a.xlsx",
    fileVersion: () => "v1",
    locale: () => "en",
    editable: () => true,
    readOnly: () => false,
    editing: () => flags.editing,
    saving: () => flags.saving,
    canFill: () => !flags.saving,
    canEdit: () => !flags.saving,
    canPaste: () => !flags.editing,
    setSaving() {},
    parsed: () => [{ name: "Data" }],
    activeSheet: () => 0,
    setActiveSheet() {},
    find: () => ({ query: () => "x", matches: () => [], refresh: async () => {}, next: async () => {} }),
    notify: (k: string) => void said.push(k),
  };
  return { flags, wrote, said, base: { ...base, view: () => base.view } as never, plain: base as never };
}
type T = ReturnType<typeof setup>;
const key = (k: string, more = {}) => ({ key: k, metaKey: true, ctrlKey: false, shiftKey: false, altKey: false, repeat: false, preventDefault() {}, ...more });

const ACTIONS: Record<string, (t: T) => unknown> = {
  "insert a row": (t) => {
    const e = createStructureEdit(t.base);
    return e.run(e.menu()[0].change);
  },
  "the insert key": (t) => createStructureEdit(t.base).handleKey(key("=", { shiftKey: true })),
  "clear contents": (t) => createCellActions(t.base).clearContents(),
  "a comment": (t) => createCellActions(t.base).openComment(),
  "a link": (t) => createCellActions(t.base).openLinkBox(),
  "a format button": (t) => createCellFormat(t.base).run("bold"),
  "a format key": (t) => createCellFormat(t.base).handleKey(key("b")),
  "the painter": (t) => createCellFormat(t.base).run("painter"),
  "other number formats": (t) => createCellFormat(t.base).openCustom(),
  "quick sort": (t) => createSortRange(t.base).quick(false),
  "the sort dialog": (t) => createSortRange(t.base).custom(),
  "the filter key": (t) => createAutoFilter(t.base).handleKey(key("l", { shiftKey: true })),
  "the filter button": (t) => createAutoFilter(t.base).toggle(),
  "a paste": (t) => createPasteFlow(t.base).paste(false, { html: null, text: "1" }),
  "a fill": (t) => createFillHandle(t.base).fill(rect(0, 0), rect(0, 0, 3), false),
  "freeze": (t) => createFreezePanes(t.plain).run("panes" as never),
  "a new pivot table": (t) => createPivotCreate(t.base).open(),
  "a pivot table refreshed": (t) => createPivotRefresh(t.base).refresh(null),
  "a chart retitled": (t) => createChartEdit(t.base).setTitle(0, "Sales"),
  "a sheet added": (t) => createSheetTabs(t.base).add(),
};

describe("while the file is being written", () => {
  it.each(Object.keys(ACTIONS))("%s: told once, nothing written", async (name) => {
    const t = setup();
    await ACTIONS[name](t);
    await settle();
    expect([t.said, t.wrote]).toEqual([["canvas_edit_busy_notice"], []]);
  });

  it("replace says so in its bar", async () => {
    const t = setup();
    const r = createCellReplace(t.base);
    for (const run of [r.replaceOne, r.replaceAll]) {
      r.close();
      await run();
      expect(r.state().status).toEqual({ key: "canvas_edit_busy_notice" });
    }
    expect(t.wrote).toEqual([]);
  });

  it("an open editor is no busy file: nothing is said", async () => {
    const t = setup();
    t.flags.editing = true;
    for (const name of ["insert a row", "clear contents", "a format button", "quick sort", "a paste", "freeze"]) await ACTIONS[name](t);
    expect(t.said).toEqual([]);
  });

  it("a held key says so once", async () => {
    const t = setup();
    const parts = [createStructureEdit(t.base), createCellFormat(t.base), createAutoFilter(t.base), createCellActions(t.base)];
    const keys = [key("=", { shiftKey: true }), key("b"), key("l", { shiftKey: true }), key("k")];
    for (const [i, part] of parts.entries()) {
      for (const repeat of [false, true, true]) expect(part.handleKey({ ...keys[i], repeat })).toBe(true);
      expect([i, t.said.splice(0)]).toEqual([i, ["canvas_edit_busy_notice"]]);
    }
    const paste = createPasteFlow(t.base);
    for (const repeat of [false, true, true]) {
      paste.handleKey({ ...key("v"), repeat });
      paste.onPaste({ preventDefault() {}, clipboardData: { getData: () => "1" } });
    }
    await settle();
    expect([t.said, t.wrote]).toEqual([["canvas_edit_busy_notice"], []]);
  });
});
