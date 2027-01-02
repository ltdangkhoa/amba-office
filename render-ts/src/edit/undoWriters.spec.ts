// Every writer of the package, over a slow save: an undo pressed while its write saves takes that
// write's own step, never the one before. A file that records a step and is not in the table fails.
import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { createAutoFilter } from "./autoFilter.js";
import { createCellActions } from "./cellActions.js";
import { createCellEditor } from "./cellEditor.js";
import { createCellFormat } from "./cellFormat.js";
import { createCellReplace } from "./replaceCells.js";
import { createChartCreate } from "./chartCreate.js";
import { createChartEdit } from "./chartEdit.js";
import { createDrawingEdit } from "./drawingEdit.js";
import { createEditHistory } from "./editHistory.js";
import { createFillHandle } from "./fillHandle.js";
import { createCondFormat } from "./condFormat.js";
import { createDataValidation } from "./dataValidation.js";
import { createDefinedNames } from "./definedNames.js";
import { createFreezePanes } from "./freezePanes.js";
import { createHideLines } from "./hideLines.js";
import { createNumberText } from "./numberText.js";
import { createNumberCheck } from "./numberCheck.js";
import { createPasteFlow } from "./pasteFlow.js";
import { rememberCopy } from "./pastePlan.js";
import { createPivotCreate } from "./pivotCreate.js";
import { createPivotFields } from "./pivotFields.js";
import { createPivotRefresh } from "./pivotRefresh.js";
import { createResizeFlow } from "./resizeFlow.js";
import { createSheetTabs } from "./sheetTabs.js";
import { createSortRange } from "./sortRange.js";
import { createStructureEdit } from "./structureEdit.js";
import { createTableEdit } from "./tableEdit.js";
import { createWorkbookTidy } from "./workbookTidy.js";
import { Axis } from "../grid/axis.js";
import { SheetGeometry } from "../grid/geometry.js";

const later = (ms = 0) => new Promise((r) => setTimeout(r, ms));
const settle = async () => {
  for (let i = 0; i < 6; i++) await later();
};

const cell = { firstRow: 1, firstCol: 1, lastRow: 1, lastCol: 1 };
const block = { firstRow: 0, firstCol: 0, lastRow: 4, lastCol: 2 };
const sheets = [{ name: "S", state: "visible" }];
const panel = { sheet: "S", name: "P", location: "A1", fields: [{ name: "A", kind: "text" }], rows: [], cols: [], values: [], filters: [], layout: "compact", totals: true, notice: null };

/** What reads answer: at once, or late (as a real host does) after the write. */
const reads: Record<string, unknown> = {
  readFilters: { sheet: null, tables: [] },
  planSort: { range: block, header: true, headers: ["A", "B", "C"] },
  readNotes: { comments: [], links: [] },
  numberCheck: { diffTotal: 1, unchecked: 0, diffs: [] },
  pivotPanel: { fileVersion: "v0", panel },
  listPivots: { pivots: [] },
  sheetTabs: { sheets },
  tidyInfo: { bloated: true },
  replaceFind: { cells: [], total: 0, truncated: false },
  readCellFormat: null,
};
/** What a write answers besides its version and revision. */
const answer = {
  after: [{ row: 2, col: 1, raw: "1" }],
  before: [{ row: 2, col: 1, raw: "" }],
  cols: [{ col: 1, previous: 8, width: 9 }],
  rows: [],
  replaced: 1,
  skipped: 0,
  capped: false,
  recalculated: 1,
  cleared: 0,
  sheets,
  active: "S",
  sheet: "Pivot",
  name: "P",
};

function setup() {
  let version = "v0";
  let n = 0;
  const open: Array<() => void> = [];
  const reverted: string[] = [];
  /** What this file's writes answer besides `answer`. */
  const more: Record<string, unknown> = {};
  const transport = new Proxy({} as Record<string, unknown>, {
    get(_t, name: string) {
      if (name in reads) return async () => (await later(), reads[name]);
      if (name === "revertOwnerEdit")
        return async (id: string) => {
          reverted.push(id);
          return { fileVersion: (version = `u${++n}`), revisionId: `u${n}` };
        };
      return () =>
        new Promise((done) =>
          open.push(() => {
            version = `v${++n}`;
            const cells = name === "writeCells" ? [{ row: 1, col: 1, value: "7", previous: "" }] : 1;
            done({ ...answer, revisionId: "own", ...more, cells, fileVersion: version });
          }),
        );
    },
  });
  const history = createEditHistory({ transport: transport as never, fileVersion: () => version, sheetName: () => "S", reload: () => {}, notify: () => {} });
  const geo = new SheetGeometry({ rows: new Axis(20, 20), cols: new Axis(6, 80), headerW: 40, headerH: 20, lastRow: 9, lastCol: 4 });
  const grid = { previewSizes: () => ({ settle() {}, drop() {} }), previewDefault: () => ({ settle() {}, drop() {} }), isLoaded: () => true, cellLoaded: async () => null, cellAt: () => null };
  const o = {
    history,
    transport,
    writer: history,
    grid,
    geometry: () => geo,
    view: () => ({ scrollX: 0, scrollY: 0, width: 800, height: 400, zoom: 1 }),
    hasFile: () => true,
    fileName: () => "a.xlsx",
    fileVersion: () => version,
    sheetName: () => "S",
    sheetNames: () => ["S"],
    parsed: () => [{ name: "S" }],
    activeSheet: () => 0,
    setActiveSheet() {},
    showSheet: () => later(),
    locale: () => "en",
    active: () => ({ row: 1, col: 1 }),
    selection: () => cell,
    cellAt: () => null,
    editable: () => true,
    readOnly: () => history.readOnly(),
    editing: () => false,
    saving: () => history.state().saving,
    canEdit: () => !history.state().saving,
    canFill: () => true,
    canPaste: () => true,
    canResize: () => true,
    isSameFile: () => false,
    readClipboard: async () => ({ html: null, text: "1" }),
    notify() {},
    select() {},
    selectRect() {},
    reveal() {},
    move() {},
    focusGrid() {},
    jump() {},
    openUrl() {},
    charts: () => [],
    setCursor() {},
    label: () => "",
    showFormulas: () => false,
    pointAt: () => ({ x: 0, y: 0 }),
    cellLoaded: async () => null,
    pivotAt: () => null,
    fileFrozen: () => null,
    find: () => ({ query: () => "a", refresh: async () => {}, matches: () => [], next: async () => {}, prev: async () => {}, open() {}, close() {} }),
    sort: { run: async () => false },
  };
  const views = { frozenView: () => null, set() {}, drop() {} };
  return { o: o as never, views, history, open, reverted, more };
}

type Ctx = ReturnType<typeof setup>;
const drawing = { anchor: 0, kind: "shape", from: { row: 1, col: 1, x: 0, y: 0 }, to: { row: 3, col: 2, x: 0, y: 0 } };

/**
 * The files that record steps: how many `record(` calls each has, and a command for each writer.
 * A command starts its write and does not wait for it.
 */
const WRITERS: Record<string, { records: number; commands: Record<string, (c: Ctx) => unknown> }> = {
  autoFilter: {
    records: 1,
    commands: {
      "a filter turned on": (c) => createAutoFilter(c.o).toggle(),
    },
  },
  cellActions: { records: 1, commands: { "cleared cells": (c) => createCellActions(c.o).clearContents() } },
  cellEditor: {
    records: 1,
    commands: {
      "a typed cell": (c) => {
        const e = createCellEditor(c.o);
        e.open("7");
        return e.commit("down");
      },
    },
  },
  cellFormat: { records: 1, commands: { "a format": (c) => createCellFormat(c.o).run("bold") } },
  chartEdit: { records: 1, commands: { "a chart title": (c) => createChartEdit(c.o).setTitle(0, "T") } },
  chartCreate: { records: 1, commands: { "a new chart": (c) => createChartCreate({ ...(c.o as object), ranges: () => [cell] } as never).add("column") } },
  drawingEdit: {
    records: 1,
    commands: { "a moved drawing": (c) => createDrawingEdit(c.o).place(drawing as never, { x: 10, y: 10, w: 40, h: 40 } as never) },
  },
  fillHandle: {
    records: 1,
    commands: { "a fill": (c) => createFillHandle(c.o).fill(cell, { ...cell, lastRow: 2 }, false) },
  },
  freezePanes: { records: 1, commands: { "frozen panes": (c) => createFreezePanes({ ...(c.o as object), view: c.views } as never).apply(1, 0) } },
  hideLines: { records: 1, commands: { "hidden rows": (c) => createHideLines(c.o).run({ axis: "rows", at: 1, count: 1, hidden: true }) } },
  numberText: { records: 1, commands: { "texts made numbers": (c) => createNumberText({ ...(c.o as object), ranges: () => [cell], cellAt: () => null } as never).run("convert") } },
  condFormat: { records: 1, commands: { "a conditional format": (c) => createCondFormat(c.o).run({ change: "clear" }) } },
  dataValidation: { records: 1, commands: { "a data validation": (c) => createDataValidation(c.o).set("A1", null) } },
  definedNames: { records: 1, commands: { "a defined name": (c) => createDefinedNames(c.o).change({ change: "delete", name: "Rate", sheet: null }) } },
  numberCheck: {
    records: 1,
    commands: {
      "accepted numbers": async (c) => {
        const check = createNumberCheck(c.o);
        await check.run();
        return check.accept("all");
      },
    },
  },
  pasteFlow: { records: 1, commands: { "a paste": (c) => createPasteFlow(c.o).paste(false, { html: null, text: "1" }) } },
  pivotCreate: {
    records: 1,
    commands: {
      "a new pivot table": async (c) => {
        const p = createPivotCreate(c.o);
        await p.open();
        return p.confirm({ rows: ["A"], cols: [], values: [], filters: [], sheetName: "" } as never);
      },
    },
  },
  pivotFields: {
    records: 1,
    commands: {
      "pivot fields": async (c) => {
        const p = createPivotFields(c.o);
        await p.open("S", "P");
        p.setDeferred(true);
        p.change((s) => ({ ...s, totals: !s.totals }));
        return p.apply();
      },
    },
  },
  pivotRefresh: { records: 1, commands: { "a refreshed pivot": (c) => createPivotRefresh(c.o).refresh(null) } },
  replaceCells: { records: 1, commands: { "a replace": (c) => createCellReplace(c.o).replaceAll() } },
  resizeFlow: {
    records: 2,
    commands: {
      "a row height": (c) => createResizeFlow(c.o).autofit({ axis: "row", index: 1, start: 20, size: 20 }),
      "the sheet's default size": (c) => createResizeFlow({ ...(c.o as object), selection: () => ({ firstRow: 0, firstCol: 0, lastRow: 19, lastCol: 5 }) } as never).resizeTo({ axis: "col", index: 1, start: 80, size: 80 }, 120),
    },
  },
  sheetTabs: { records: 1, commands: { "a new sheet": (c) => createSheetTabs(c.o).add() } },
  sortRange: {
    records: 1,
    commands: {
      "a sort": (c) => createSortRange(c.o).run({ range: block, keyCol: 0, descending: false, header: true }),
    },
  },
  structureEdit: { records: 1, commands: { "an inserted row": (c) => createStructureEdit(c.o).run({ axis: "rows", action: "insert", at: 1, count: 1 }) } },
  tableEdit: {
    records: 1,
    commands: {
      "a table row": (c) => createTableEdit(c.o).addRow("T", 5, 0),
      "a table option": (c) => createTableEdit(c.o).setOptions("T", { bandedRows: false }),
      "a grown table": (c) => createTableEdit(c.o).expand("T", 5, 0),
    },
  },
  workbookTidy: {
    records: 1,
    commands: {
      "a clean-up": async (c) => {
        const t = createWorkbookTidy(c.o);
        await t.refresh();
        t.ask();
        return t.confirm();
      },
    },
  },
};

describe("an undo pressed while a write saves", () => {
  const cases = Object.entries(WRITERS).flatMap(([file, w]) => Object.entries(w.commands).map(([name, run]) => ({ file, name, run })));

  it.each(cases)("$file: takes the step of $name, not the one before", async ({ run }) => {
    const c = setup();
    const replay = async () => (c.reverted.push("before"), true);
    c.history.record({ sheet: "S", cells: [], replay });
    void run(c);
    for (let i = 0; i < 50 && !c.open.length; i++) await later();
    const undone = c.history.undo();
    await settle();
    expect(c.reverted).toEqual([]);
    c.open.shift()!();
    await undone;
    await settle();
    expect(c.reverted).toEqual(["own"]);
    expect(c.history.state().undoStack).toHaveLength(1);
  });

  it.each(cases)("$file: $name that changed nothing (no revision) leaves the step before it", async ({ run }) => {
    const c = setup();
    c.more.revisionId = null;
    c.history.record({ sheet: "S", cells: [], replay: async () => (c.reverted.push("before"), true) });
    void run(c);
    for (let i = 0; i < 50 && !c.open.length; i++) await later();
    const undone = c.history.undo();
    // A writer that keeps the old values writes them back instead: that answers here, too.
    for (let i = 0; i < 4; i++) {
      c.open.shift()?.();
      await settle();
    }
    await undone;
    expect(c.reverted).not.toContain("before");
  });

  it("the paste key, then undo while the clipboard is read: the paste is undone, or nothing", async () => {
    for (const clip of [{ html: null, text: "1" }, null]) {
      const c = setup();
      c.history.record({ sheet: "S", cells: [], replay: async () => (c.reverted.push("before"), true) });
      const flow = createPasteFlow({ ...(c.o as object), readClipboard: () => later(20).then(() => clip) } as never);
      flow.handleKey({ key: "v", ctrlKey: true, metaKey: false, altKey: false, shiftKey: false });
      const pressed = c.history.undo();
      for (let i = 0; i < 100 && clip && !c.open.length; i++) await later(5);
      expect(c.reverted).toEqual([]);
      c.open.shift()?.();
      await pressed;
      expect(c.reverted).toEqual(clip ? ["own"] : []);
    }
  });

  it("sizes that wait for another write are undone, not that write", async () => {
    const c = setup();
    void WRITERS.structureEdit.commands["an inserted row"](c);
    const size = WRITERS.resizeFlow.commands["a row height"](c);
    const pressed = c.history.undo();
    c.open.shift()!();
    for (let i = 0; i < 100 && !c.open.length; i++) await later(5);
    expect(c.reverted).toEqual([]);
    c.open.shift()!();
    await Promise.all([size, pressed]);
    expect(c.history.state().undoStack).toHaveLength(1);
    expect(c.history.state().redoStack[0].resize).toBeTruthy();
  });

  it("a redo pressed meanwhile does nothing: the write ended the redo steps", async () => {
    const c = setup();
    const replayed: string[] = [];
    c.history.record({ sheet: "S", cells: [], replay: async (side) => (replayed.push(side), true) });
    await c.history.undo();
    void WRITERS.structureEdit.commands["an inserted row"](c);
    const redone = c.history.redo();
    c.open.shift()!();
    await redone;
    expect(replayed).toEqual(["before"]);
    expect(c.history.state().undoStack).toHaveLength(1);
  });

  it("every file that records a step is in the table, with all its record calls", () => {
    const dir = resolve(import.meta.dirname);
    const found: Record<string, number> = {};
    for (const f of readdirSync(dir)) {
      if (!f.endsWith(".ts") || f.endsWith(".spec.ts") || f === "editHistory.ts") continue;
      const n = readFileSync(resolve(dir, f), "utf8").match(/\.record\(/g)?.length;
      if (n) found[f.slice(0, -3)] = n;
    }
    expect(found).toEqual(Object.fromEntries(Object.entries(WRITERS).map(([file, w]) => [file, w.records])));
  });
});


describe("a cut whose cells a step moves or changes", () => {
  const format = (kind: string) => (c: Ctx) => createCellFormat(c.o).run(kind);
  const table = (run: (t: ReturnType<typeof createTableEdit>) => unknown) => (c: Ctx) => run(createTableEdit(c.o));
  const inTable = (name: string, rect: object) => (c: Ctx) => ({ ...(c.o as object), tables: () => [{ name, range: { ...cell, ...rect }, headerRows: 1, totalsRows: 0 }] }) as never;
  /** The command, and whether the cut of B2 on sheet S ends with it. */
  const CASES: Array<[string, boolean, (c: Ctx) => unknown]> = [
    ["a value typed into it", true, WRITERS.cellEditor.commands["a typed cell"]],
    ["its cells cleared", true, WRITERS.cellActions.commands["cleared cells"]],
    ["a paste over it", true, WRITERS.pasteFlow.commands["a paste"]],
    ["a fill over it", true, (c) => createFillHandle(c.o).fill({ ...cell, firstRow: 0, lastRow: 0 }, cell, false)],
    ["a replace of all", true, WRITERS.replaceCells.commands["a replace"]],
    ["a merge that empties cells", true, (c) => ((c.more.cleared = 1), format("merge")(c))],
    ["a sort", true, WRITERS.sortRange.commands["a sort"]],
    ["a row inserted", true, WRITERS.structureEdit.commands["an inserted row"]],
    ["a table row added", true, WRITERS.tableEdit.commands["a table row"]],
    ["a total row", true, table((t) => t.setOptions("T", { totalsRow: true }))],
    ["a header row turned off", true, table((t) => t.setOptions("T", { headerRow: false }))],
    ["a table made without headers", true, table((t) => t.create(block, false))],
    ["its table column filled", true, (c) => createTableEdit(inTable("T", { lastRow: 5 })(c)).fillColumn("T", 3, 1)],
    ["its table turned into a range", true, (c) => createTableEdit(inTable("T", { lastRow: 5 })(c)).convertToRange("T")],
    ["a sheet deleted", true, (c) => createSheetTabs(c.o).remove("S")],
    ["a format", false, format("bold")],
    ["banded rows", false, table((t) => t.setOptions("T", { bandedRows: false }))],
    ["another table column filled", false, (c) => createTableEdit(inTable("T", { lastRow: 5, lastCol: 2 })(c)).fillColumn("T", 3, 2)],
    ["a table grown elsewhere", false, (c) => createTableEdit(inTable("T", { lastRow: 5 })(c)).expand("T", 6, 1)],
    ["a fill next to it", false, (c) => createFillHandle(c.o).fill(cell, { ...cell, firstRow: 2, lastRow: 2 }, false)],
    ["a chart title", false, WRITERS.chartEdit.commands["a chart title"]],
    ["a new chart", false, WRITERS.chartCreate.commands["a new chart"]],
    ["a row height", false, WRITERS.resizeFlow.commands["a row height"]],
    ["hidden rows", false, WRITERS.hideLines.commands["hidden rows"]],
    ["texts made numbers", false, WRITERS.numberText.commands["texts made numbers"]],
    ["a conditional format", false, WRITERS.condFormat.commands["a conditional format"]],
    ["a data validation", false, WRITERS.dataValidation.commands["a data validation"]],
    ["a defined name", false, WRITERS.definedNames.commands["a defined name"]],
    ["frozen panes", false, WRITERS.freezePanes.commands["frozen panes"]],
  ];

  it.each(CASES)("%s: ended %s, and so with its undo and redo", async (_name, ends, run) => {
    const c = setup();
    const said: string[] = [];
    const cut = createPasteFlow({ ...(c.o as object), isSameFile: () => true, cellsMoved: c.history.cellsMoved, notify: (k: string) => said.push(k) } as never);
    c.history.onChange(() => cut.cellsChanged());
    const mark = () => {
      rememberCopy({ projectId: "p", filePath: "f", sheet: "S", text: "1", rows: [1], firstCol: 1, refs: [[null]] } as never);
      said.length = 0;
      cut.markCut(cell);
      expect(cut.state().cutMark).not.toBeNull();
    };
    const look = (when: string) => {
      expect(cut.state().cutMark === null, when).toBe(ends);
      expect(said, when).toEqual(ends ? ["canvas_cut_ready", "canvas_cut_dropped"] : ["canvas_cut_ready"]);
    };
    mark();
    void run(c);
    for (let i = 0; i < 50 && !c.open.length; i++) await later();
    c.open.shift()!();
    await settle();
    look("written");
    mark();
    await c.history.undo();
    look("undone");
    mark();
    const redone = c.history.redo();
    await settle();
    c.open.shift()!();
    await redone;
    look("redone");
    rememberCopy(null);
  });
});
