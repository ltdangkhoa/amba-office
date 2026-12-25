// Every command that asks, reads or waits before it writes, over a real edit history: the write goes
// to the sheet (and cells) it was chosen on although another sheet is shown by then, and is refused
// with a notice when someone else changed the file meanwhile. `sortRange`, `autoFilter`,
// `replaceCells` and the table questions have theirs with the Vue parts.
import { describe, expect, it } from "vitest";
import { Axis } from "../grid/axis.js";
import { SheetGeometry } from "../grid/geometry.js";
import { createCellActions } from "./cellActions.js";
import { createCellEditor } from "./cellEditor.js";
import { createCellFormat } from "./cellFormat.js";
import { createChartEdit } from "./chartEdit.js";
import { createDrawingEdit } from "./drawingEdit.js";
import { createEditHistory, type EditHistory } from "./editHistory.js";
import { createFillHandle } from "./fillHandle.js";
import { createPasteFlow } from "./pasteFlow.js";
import { rememberCopy } from "./pastePlan.js";
import { createPivotCreate } from "./pivotCreate.js";
import { createResizeFlow } from "./resizeFlow.js";
import { createStructureEdit } from "./structureEdit.js";
import { createTableEdit, tableColumnFillAt, tableExpandAt } from "./tableEdit.js";
import { createWorkbookTidy } from "./workbookTidy.js";

const rect = (firstRow: number, firstCol: number, lastRow = firstRow, lastCol = firstCol) => ({ firstRow, firstCol, lastRow, lastCol });
const settle = async () => {
  for (let i = 0; i < 6; i++) await new Promise((r) => setTimeout(r, 0));
};
function held<T>() {
  let go!: (v: T) => void;
  const wait = new Promise<T>((r) => (go = r));
  return { wait, go };
}
const geometry = () => new SheetGeometry({ rows: new Axis(40, 20), cols: new Axis(10, 64), headerW: 40, headerH: 20, lastRow: 9, lastCol: 4 });
const point = (row: number, col: number) => ({ clientX: 40 + 64 * col + 10, clientY: 20 + 20 * row + 5, ctrlKey: false, altKey: false });
const press = (row = 0, col = 0) => ({ ...point(row, col), button: 0, preventDefault() {}, stopPropagation() {} });

/** A file with the sheets "Data" (B3:C4 selected, B3 active) and "Other" (A1), and the parts over it. */
function setup() {
  const s = { sheet: "Data", sel: rect(2, 1, 3, 2), active: { row: 2, col: 1 }, version: "v0", geo: geometry(), saving: false };
  const wrote: unknown[][] = [];
  const said: string[] = [];
  const timers: Array<() => void> = [];
  let n = 0;
  const own: Record<string, (...a: unknown[]) => unknown> = { previewFill: async () => ({ text: "", mode: null }) };
  // Every write is noted without its base version; reads are given per test in `own`.
  const transport = new Proxy({} as Record<string, unknown>, {
    get: (_t, name: string) =>
      own[name] ??
      (async (...a: unknown[]) => {
        wrote.push([name, ...a.filter((x) => !/^(v0|own\d+|outside)$/.test(String(x)))]);
        const id = `own${++n}`;
        return { fileVersion: id, revisionId: `r${n}`, cells: [], rows: [], cols: [], after: [], cleared: 0 };
      }),
  }) as never;
  const history: EditHistory = createEditHistory({ transport, fileVersion: () => s.version, sheetName: () => s.sheet, reload: () => reload(), notify: (k) => said.push(k) });
  /** The grid shows the file of now. */
  function reload() {
    const before = s.version;
    s.version = history.baseVersion() ?? before;
    history.fileVersionChanged(s.version, before);
  }
  const base = {
    transport,
    writer: history,
    sheetName: () => s.sheet,
    fileMark: () => String(history.outsideChanges()),
    selection: () => s.sel,
    active: () => s.active,
    geometry: () => s.geo as never,
    view: () => ({ width: 700, height: 500, scrollLeft: 0, scrollTop: 0 }),
    hasFile: () => true,
    fileName: () => "a.xlsx",
    locale: () => "en",
    editable: () => true,
    canEdit: () => true,
    readOnly: () => false,
    editing: () => false,
    saving: () => s.saving || history.state().saving,
    pointAt: (e: { clientX: number; clientY: number }) => ({ x: e.clientX, y: e.clientY }),
    notify: (k: string) => void said.push(k),
    setTimer: (fn: () => void) => timers.push(fn),
    clearTimer: () => {},
  };
  return {
    s,
    base,
    own,
    history,
    wrote,
    said,
    fire: () => timers.splice(0).forEach((fn) => fn()),
    /** Another sheet is shown, with its own selection and sizes. */
    other() {
      Object.assign(s, { sheet: "Other", sel: rect(0, 0), active: { row: 0, col: 0 }, geo: new SheetGeometry({ rows: new Axis(40, 50), cols: new Axis(10, 100), headerW: 40, headerH: 20, lastRow: 1, lastCol: 1 }) });
    },
    outside: () => void (s.version = "outside"),
  };
}
type T = ReturnType<typeof setup>;

/** `choose` starts the command and gives what ends its wait. */
const COMMANDS: Record<string, { choose: (t: T) => Promise<() => unknown> | (() => unknown); wrote: unknown[] }> = {
  "insert rows, from an open menu": {
    choose: (t) => {
      const e = createStructureEdit(t.base as never);
      const change = e.menu()[0].change;
      const at = e.here();
      return () => e.run(change, at);
    },
    wrote: ["changeStructure", "Data", "rows", "insert", 2, 2],
  },
  comment: {
    choose: (t) => {
      const a = createCellActions(t.base as never);
      a.openComment();
      return () => a.saveComment("check");
    },
    wrote: ["editNote", "Data", 2, 1, { kind: "setComment", text: "check" }],
  },
  "link to a cell of its own sheet": {
    choose: (t) => {
      const a = createCellActions(t.base as never);
      a.openLinkBox();
      return () => a.saveLink("B9");
    },
    wrote: ["editNote", "Data", 2, 1, { kind: "setLink", location: "Data!B9" }],
  },
  "create pivot": {
    choose: async (t) => {
      t.own.planSort = async () => ({ range: rect(0, 0, 5, 2), header: true, headers: ["a", "b", "c"] });
      const p = createPivotCreate({ ...t.base, showSheet: async () => {} } as never);
      await p.open();
      return () => p.confirm({ rows: ["a"], cols: [], value: "b", agg: "sum", filters: [] } as never);
    },
    wrote: ["createPivot", { source: "Data!A1:C6", rows: ["a"], cols: [], values: [{ field: "b", agg: "sum" }], filters: [], at: null }],
  },
  "chart title": {
    choose: (t) => {
      const c = createChartEdit(t.base as never).pinned();
      return () => c.setTitle(3, "Sales");
    },
    wrote: ["editChart", "Data", 3, { op: "set_chart_title", text: "Sales" }],
  },
  "paste after the clipboard was read": {
    choose: (t) => {
      const clip = held<{ html: null; text: string }>();
      const p = createPasteFlow({ ...t.base, canPaste: () => true, isSameFile: () => false, selectRect: () => {}, readClipboard: () => clip.wait } as never);
      const done = p.paste(true);
      return () => (clip.go({ html: null, text: "x" }), done);
    },
    wrote: ["paste", "Data"],
  },
  "paste key without a paste event": {
    choose: (t) => {
      const p = createPasteFlow({ ...t.base, canPaste: () => true, isSameFile: () => false, selectRect: () => {}, readClipboard: async () => ({ html: null, text: "x" }) } as never);
      p.handleKey({ key: "v", ctrlKey: true, metaKey: false, altKey: false, shiftKey: false });
      return () => t.fire();
    },
    wrote: ["paste", "Data"],
  },
  "a dragged fill": {
    choose: (t) => {
      const f = createFillHandle({ ...t.base, canFill: () => true, selectRect: () => {}, cellLoaded: async () => null } as never);
      f.pointerDown(press());
      f.pointerMove(point(5, 1));
      return () => f.pointerUp({ ctrlKey: false, altKey: false });
    },
    wrote: ["fill", "Data", rect(2, 1, 3, 2), rect(2, 1, 5, 2), false],
  },
  "a dragged column width": {
    choose: (t) => {
      const r = resizer(t);
      r.pointerDown({ ...press(), clientX: 40 + 64 * 2, clientY: 10 });
      r.pointerMove({ clientX: 40 + 64 * 2 + 30, clientY: 10 });
      return () => r.pointerUp();
    },
    wrote: ["resize", "Data"],
  },
  "a width that waits for another write": {
    choose: (t) => {
      t.s.saving = true;
      const r = resizer(t);
      void r.resizeTo({ axis: "col", index: 1, start: 104, size: 64 } as never, 90);
      return () => ((t.s.saving = false), t.fire());
    },
    wrote: ["resize", "Data"],
  },
  "a default width that waits": {
    choose: (t) => {
      t.s.saving = true;
      t.s.sel = rect(0, 0, 1048575, 16383);
      const r = resizer(t);
      void r.resizeTo({ axis: "col", index: 1, start: 104, size: 64 } as never, 90);
      return () => ((t.s.saving = false), t.fire());
    },
    wrote: ["resizeDefault", "Data"],
  },
  "a nudged drawing": {
    choose: (t) => {
      const d = drawings(t);
      d.pick(60, 40);
      d.nudgeBy(1, 0);
      return () => t.fire();
    },
    wrote: ["moveDrawing", "Data", 7],
  },
  "a dragged drawing": {
    choose: (t) => {
      const d = drawings(t);
      d.press(60, 40);
      d.move({ x: 100, y: 60 });
      return () => d.up();
    },
    wrote: ["moveDrawing", "Data", 7],
  },
};

function resizer(t: T) {
  return createResizeFlow({
    ...t.base,
    showFormulas: () => false,
    canResize: () => true,
    grid: { previewSizes: () => ({ settle() {}, drop() {} }), textWidth: () => 9, cellAt: () => null, isLoaded: () => true, cellLoaded: async () => null },
    label: () => "",
    setCursor: () => {},
  } as never);
}
function drawings(t: T) {
  const chart = { anchor: 7, kind: "picture", name: "Logo", from: { row: 0, col: 0, dx: 0, dy: 0 }, to: null, width: 100, height: 60 };
  return createDrawingEdit({ ...t.base, charts: () => [chart] } as never);
}

describe.each(Object.entries(COMMANDS))("%s", (_name, c) => {
  it("goes to the sheet it was chosen on", async () => {
    const alone = setup();
    await (await c.choose(alone))();
    await settle();
    const t = setup();
    const end = await c.choose(t);
    t.other();
    await end();
    await settle();
    expect(t.wrote[0]?.slice(0, c.wrote.length)).toEqual(c.wrote);
    // The very write that is made when no other sheet is shown.
    expect(t.wrote).toEqual(alone.wrote);
  });

  it("is refused with the notice when someone else changed the file", async () => {
    const t = setup();
    const end = await c.choose(t);
    t.outside();
    await end();
    await settle();
    expect([t.wrote, t.said.filter((k) => k !== "fmt_painter_armed")]).toEqual([[], ["canvas_edit_conflict"]]);
  });
});

describe("what a command cannot finish on another sheet", () => {
  it("a double-click fill whose cells were being read writes nothing and says so", async () => {
    const t = setup();
    const cell = held<unknown>();
    const f = createFillHandle({ ...t.base, canFill: () => true, selectRect: () => {}, cellLoaded: () => cell.wait } as never);
    const done = f.doubleClick(press());
    t.other();
    cell.go({ cell: { value: { kind: "number", value: 1 } } });
    await done;
    expect([t.wrote, t.said]).toEqual([[], ["canvas_edit_busy_notice"]]);
  });

  it("AutoFit whose cells were being read writes nothing and says so", async () => {
    const t = setup();
    const cell = held<null>();
    const r = createResizeFlow({
      ...t.base,
      showFormulas: () => false,
      canResize: () => true,
      grid: { previewSizes: () => ({ settle() {}, drop() {} }), textWidth: () => 90, cellAt: () => ({ cell: { text: "wide" }, style: {} }), isLoaded: () => false, cellLoaded: () => cell.wait },
      label: () => "",
      setCursor: () => {},
    } as never);
    const done = r.autofit({ axis: "col", index: 1, start: 104, size: 64 } as never);
    t.other();
    cell.go(null);
    await done;
    expect([t.wrote, t.said]).toEqual([[], ["canvas_edit_busy_notice"]]);
  });
});

describe("a cut", () => {
  it("is not moved when someone else changed the file since: its cells may lie elsewhere", async () => {
    const t = setup();
    const cell = { row: 0, col: 0, cell: { text: "x", value: { kind: "text", value: "x" } } };
    rememberCopy({ text: "x", projectId: "p", filePath: "a.xlsx", sheet: "Data", rows: [0], firstCol: 0, refs: [[cell]], valuesOnly: false } as never);
    const p = createPasteFlow({ ...t.base, canPaste: () => true, isSameFile: () => true, selectRect: () => {}, readClipboard: async () => null } as never);
    p.markCut(rect(0, 0));
    expect(p.state().cutMark).not.toBeNull();
    t.outside();
    await p.paste(false, { html: null, text: "x" });
    rememberCopy(null);
    expect([t.wrote, t.said, p.state().cutMark]).toEqual([[], ["canvas_cut_ready", "canvas_edit_conflict"], null]);
  });
});

describe("the tidy", () => {
  it("is refused when the file changed since it was asked", async () => {
    const t = setup();
    t.own.tidyInfo = async () => ({ bloated: true, removableCells: 5, ownFormatCells: 0, sameFormatCells: 0, unusedNamedStyles: 0 });
    const w = createWorkbookTidy({ ...t.base, clock: { now: () => 0, every: () => () => {} } } as never);
    await w.refresh();
    w.ask();
    t.outside();
    await w.confirm();
    expect([t.wrote, t.said]).toEqual([[], ["canvas_edit_conflict"]]);
  });
});

describe("what follows a typed value", () => {
  // Both sheets have a table; only Data's is next to what is typed.
  const TABLES: Record<string, unknown[]> = { Data: [{ name: "Sales", range: rect(0, 0, 3, 2), headerRows: 1, totalsRows: 0 }], Other: [{ name: "Costs", range: rect(0, 0, 3, 2), headerRows: 1, totalsRows: 0 }] };
  async function typed(row: number, text: string, twice = false) {
    const t = setup();
    t.s.active = { row, col: 1 };
    const tables = createTableEdit({ ...t.base, select: () => {} } as never);
    const shown = () => TABLES[t.s.sheet] as never;
    const answer = held<void>();
    t.own.writeCells = async (sheet: unknown) => {
      t.wrote.push(["writeCells", sheet]);
      await answer.wait;
      return { fileVersion: "own1", revisionId: "r1", cells: [] };
    };
    const ed = createCellEditor({
      history: t.history,
      sheetName: () => t.s.sheet,
      active: () => t.s.active,
      cellAt: () => null,
      editable: () => true,
      move: () => {},
      focusGrid: () => {},
      tableExpandAt: (r: number, c: number) => {
        const at = tables.here();
        const name = tableExpandAt(shown(), r, c);
        return name ? () => tables.expand(name, r, c, at) : null;
      },
      tableColumnFillAt: (r: number, c: number) => {
        const at = tables.here();
        const name = tableColumnFillAt(shown(), r, c);
        return name ? () => tables.fillColumn(name, r, c, at) : null;
      },
    } as never);
    ed.open(text);
    let done = ed.commit("down");
    if (twice) {
      t.s.active = { row, col: 2 };
      ed.open(text);
      done = ed.commit("down");
    }
    t.other();
    answer.go();
    await done;
    await settle();
    return t.wrote.map((c) => c.slice(0, 3));
  }

  it("the table that grows is the one of its own sheet", async () => {
    expect(await typed(4, "9")).toEqual([["writeCells", "Data"], ["expandTable", "Data", "Sales"]]);
  });

  it("behind another write no table grows on a sheet left meanwhile: that write may have grown it", async () => {
    expect(await typed(4, "9", true)).toEqual([["writeCells", "Data"], ["expandTable", "Data", "Sales"], ["writeCells", "Data"]]);
  });

  it("the column that a formula fills is the one of its own sheet", async () => {
    expect(await typed(2, "=1+1")).toEqual([["writeCells", "Data"], ["fillTableColumn", "Data", "Sales"]]);
  });
});

describe("a box beside the grid acts on what is selected at its OK", () => {
  const BOXES = {
    "insert cells": (t: T) => {
      const e = createStructureEdit(t.base as never);
      e.openDialog("insert");
      return { ok: () => e.confirm("shift-down"), wrote: ["shiftCells", "Data", rect(5, 1, 8, 1), "down"] };
    },
    "delete entire rows": (t: T) => {
      const e = createStructureEdit(t.base as never);
      e.openDialog("delete");
      return { ok: () => e.confirm("rows"), wrote: ["changeStructure", "Data", "rows", "delete", 5, 4] };
    },
    "custom number format": (t: T) => {
      const f = createCellFormat(t.base as never);
      f.openCustom();
      return { ok: () => f.applyCustom("0.0"), wrote: ["format", "Data", [rect(5, 1, 8, 1)], { kind: "style", style: { num_format: "0.0" } }] };
    },
  };

  it.each(Object.keys(BOXES) as Array<keyof typeof BOXES>)("%s: the cells highlighted now, and nothing on another sheet", async (k) => {
    const t = setup();
    const box = BOXES[k](t);
    t.s.sel = rect(5, 1, 8, 1);
    expect(await box.ok()).toBe(true);
    expect(t.wrote).toEqual([box.wrote]);
    const away = setup();
    const late = BOXES[k](away);
    away.other();
    expect(await late.ok()).toBe(false);
    expect([away.wrote, away.said]).toEqual([[], []]);
  });

  it.each(Object.keys(BOXES) as Array<keyof typeof BOXES>)("%s: says that the file is busy when a write still saves", async (k) => {
    const t = setup();
    const box = BOXES[k](t);
    t.s.saving = true;
    await box.ok();
    expect([t.wrote, t.said]).toEqual([[], ["canvas_edit_busy_notice"]]);
  });
});

describe("the comment box", () => {
  function opened() {
    const t = setup();
    const a = createCellActions({ ...t.base, names: t.history } as never);
    a.openComment();
    return { ...t, a };
  }

  it("with text whose cells were moved is shown again to be copied, and never written", async () => {
    const t = opened();
    t.a.typing({ text: "check" });
    t.a.openLinkBox();
    t.history.record({ sheet: "Data", cells: [], moves: ["Data"], replay: async () => true });
    t.a.openComment();
    expect(t.a.state().dialog?.typed).toEqual({ text: "check" });
    expect(await t.a.saveComment("check")).toBe(false);
    expect(t.wrote).toEqual([]);
  });

  it("follows its sheet when that is renamed, and back when that is undone", async () => {
    const t = opened();
    t.history.record({ sheet: "Sales", cells: [], renamed: { from: "Data", to: "Sales" }, replay: async () => true });
    t.other();
    await t.a.saveComment("check");
    expect(t.wrote).toEqual([["editNote", "Sales", 2, 1, { kind: "setComment", text: "check" }]]);
    const back = opened();
    back.history.record({ sheet: "Sales", cells: [], renamed: { from: "Data", to: "Sales" }, replay: async () => true });
    await back.history.undo();
    await back.a.saveComment("check");
    expect(back.wrote).toEqual([["editNote", "Data", 2, 1, { kind: "setComment", text: "check" }]]);
  });

  it("stays open with its text and never writes once its cell moved, also by an undo", async () => {
    const row = { sheet: "Data", cells: [], moves: ["Data"], replay: async () => true };
    const t = opened();
    t.history.record(row);
    for (let i = 0; i < 2; i++) expect(await t.a.saveComment("check")).toBe(false);
    expect([t.wrote, t.said, t.a.state().dialog?.kind]).toEqual([[], ["canvas_cells_moved", "canvas_cells_moved"], "comment"]);
    // Opened again on its cell it writes, until that insert is undone.
    t.a.close();
    t.a.openLinkBox();
    await t.history.undo();
    expect(await t.a.saveLink("https://example.org")).toBe(false);
    expect([t.wrote, t.a.state().dialog?.kind]).toEqual([[], "link"]);
    const other = opened();
    other.history.record({ ...row, sheet: "Other", moves: ["Other"] });
    other.history.record({ sheet: "Data", cells: [{ row: 2, col: 1, before: "", after: "x" }] });
    expect(await other.a.saveComment("check")).toBe(true);
  });

  it("never writes after someone else's change, however often Save is pressed; the box stays with its text", async () => {
    const t = opened();
    t.outside();
    for (let i = 0; i < 3; i++) expect(await t.a.saveComment("check")).toBe(false);
    expect([t.wrote, new Set(t.said), t.a.state().dialog?.kind]).toEqual([[], new Set(["canvas_edit_conflict"]), "comment"]);
    // Opened again on its cell it writes.
    t.a.close();
    t.a.openLinkBox();
    expect(await t.a.saveLink("https://example.org")).toBe(true);
    t.a.openLinkBox();
    t.outside();
    for (let i = 0; i < 2; i++) expect(await t.a.saveLink("https://example.org/2")).toBe(false);
    expect([t.wrote.length, t.a.state().dialog?.kind]).toEqual([1, "link"]);
  });
});

describe("the new pivot table's dialog", () => {
  it("makes no pivot table from a range that moved, before or after it opened", async () => {
    const choice = { rows: ["a"], cols: [], values: [{ field: "b", agg: "sum" }], filters: [], target: "newSheet" } as never;
    const row = { sheet: "Data", cells: [], moves: ["Data"], replay: async () => true };
    const t = setup();
    const plan = held<unknown>();
    t.own.planSort = () => plan.wait;
    const p = createPivotCreate({ ...t.base, cellsMoved: t.history.cellsMoved, showSheet: async () => {} } as never);
    const opening = p.open();
    t.history.record(row);
    plan.go({ range: rect(0, 0, 5, 2), header: true, headers: ["a", "b", "c"] });
    await opening;
    expect([p.state().dialog, t.said]).toEqual([null, ["canvas_cells_moved"]]);
    await p.open();
    expect(p.state().dialog).not.toBeNull();
    await t.history.undo();
    expect(await p.confirm(choice)).toBe(false);
    expect([t.wrote, p.state().dialog, t.said.pop()]).toEqual([[], null, "canvas_cells_moved"]);
  });
});

describe("the locked painter", () => {
  it("lets go with one notice after someone else changed the file", async () => {
    const t = setup();
    let up = () => {};
    const f = createCellFormat({ ...t.base, onPointerUp: (fn: () => void) => ((up = fn), () => (up = () => {})) } as never);
    await f.run("painter", "lock");
    t.outside();
    for (let i = 0; i < 2; i++) {
      up();
      await settle();
    }
    expect([t.wrote, t.said, f.state().painter]).toEqual([[], ["fmt_painter_armed", "canvas_edit_conflict"], null]);
  });
});
